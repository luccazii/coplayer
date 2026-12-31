//! Shared read-only rules service for desktop chat turns and MCP `search_game_rules`.
use std::collections::HashSet;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::client::{self, validate_api_url};
use super::diagnostics::LookupTrace;
use super::{PoE2RetrievalMode, RetrievalOutcome, RetrievalPlan, planner};

pub(crate) const CONTEXTUAL_DEADLINE: Duration = Duration::from_millis(8_000);
pub(crate) const DEEP_DEADLINE: Duration = Duration::from_millis(15_000);
pub(crate) const RESERVED_GENERATION_TIME: Duration = Duration::from_millis(3_000);
pub(crate) const MIN_PLANNER_BUDGET: Duration = Duration::from_millis(800);
pub(crate) const MIN_LOOKUP_BUDGET: Duration = Duration::from_millis(400);
pub(crate) const MIN_REFINEMENT_BUDGET: Duration = Duration::from_millis(1_200);
const DEFAULT_FAST_LOOKUP_TIMEOUT: Duration = Duration::from_secs(6);
const MAX_PLANNER_STEP_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExecutionPath {
    Fast,
    Contextual,
    Deep,
}

impl ExecutionPath {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Contextual => "contextual",
            Self::Deep => "deep",
        }
    }

    pub(crate) fn max_model_calls(self) -> u8 {
        match self {
            Self::Fast => 1,
            Self::Contextual => 2,
            Self::Deep => 3,
        }
    }

    pub(crate) fn max_host_requests(self) -> u8 {
        match self {
            Self::Fast | Self::Contextual => 1,
            Self::Deep => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BatchSkipReason {
    HostCapReached,
    DuplicateQuery,
    BudgetExhausted,
}

/// Enforces the Fast / Contextual / Deep call limits, shared deadline,
/// reserved generation window, duplicate suppression, and snapshot pinning.
pub(crate) struct TurnRulesBudget {
    started: Instant,
    initial_path: ExecutionPath,
    path: ExecutionPath,
    contextual_deadline: Duration,
    deep_deadline: Duration,
    reserved_generation: Duration,
    model_calls: u8,
    host_batches: u8,
    host_requests: u8,
    seen_queries: HashSet<[u8; 32]>,
    pinned_snapshot_id: Option<i64>,
    timeout_stage: &'static str,
}

impl TurnRulesBudget {
    pub(crate) fn new(initial_path: ExecutionPath) -> Self {
        Self::with_timings(
            initial_path,
            CONTEXTUAL_DEADLINE,
            DEEP_DEADLINE,
            RESERVED_GENERATION_TIME,
        )
    }

    pub(crate) fn with_timings(
        initial_path: ExecutionPath,
        contextual_deadline: Duration,
        deep_deadline: Duration,
        reserved_generation: Duration,
    ) -> Self {
        Self {
            started: Instant::now(),
            initial_path,
            path: initial_path,
            contextual_deadline,
            deep_deadline,
            reserved_generation,
            model_calls: 0,
            host_batches: 0,
            host_requests: 0,
            seen_queries: HashSet::new(),
            pinned_snapshot_id: None,
            timeout_stage: "none",
        }
    }

    pub(crate) fn initial_path(&self) -> ExecutionPath {
        self.initial_path
    }

    pub(crate) fn path(&self) -> ExecutionPath {
        self.path
    }

    pub(crate) fn host_batches(&self) -> u8 {
        self.host_batches
    }

    pub(crate) fn remaining_host_requests(&self) -> usize {
        usize::from(
            self.path
                .max_host_requests()
                .saturating_sub(self.host_requests),
        )
    }

    pub(crate) fn record_http_requests(&mut self, count: usize) {
        let added = u8::try_from(count).unwrap_or(u8::MAX);
        self.host_requests = self.host_requests.saturating_add(added);
    }

    pub(crate) fn pinned_snapshot_id(&self) -> Option<i64> {
        self.pinned_snapshot_id
    }

    pub(crate) fn timeout_stage(&self) -> &'static str {
        self.timeout_stage
    }

    pub(crate) fn mark_timeout(&mut self, stage: &'static str) {
        if self.timeout_stage == "none" {
            self.timeout_stage = stage;
        }
    }

    fn active_deadline(&self) -> Duration {
        match self.path {
            ExecutionPath::Fast => DEFAULT_FAST_LOOKUP_TIMEOUT + self.reserved_generation,
            ExecutionPath::Contextual => self.contextual_deadline,
            ExecutionPath::Deep => self.deep_deadline,
        }
    }

    pub(crate) fn remaining_for_work(&self) -> Duration {
        let elapsed = self.started.elapsed();
        self.active_deadline()
            .saturating_sub(elapsed)
            .saturating_sub(self.reserved_generation)
    }

    pub(crate) fn can_run_planner(&self) -> bool {
        self.model_calls + 1 < self.path.max_model_calls()
            && self.remaining_for_work() >= MIN_PLANNER_BUDGET
    }

    pub(crate) fn planner_timeout(&self) -> Duration {
        self.remaining_for_work().min(MAX_PLANNER_STEP_TIMEOUT)
    }

    pub(crate) fn record_model_call(&mut self) -> bool {
        if self.model_calls >= self.path.max_model_calls() {
            return false;
        }

        self.model_calls += 1;

        true
    }

    pub(crate) fn can_run_host_batch(&self) -> bool {
        self.host_batches < self.path.max_host_requests()
            && self.remaining_host_requests() > 0
            && self.remaining_for_work() >= MIN_LOOKUP_BUDGET
    }

    pub(crate) fn try_escalate_to_deep(&mut self) -> bool {
        if self.path != ExecutionPath::Contextual
            || self.host_batches != 1
            || self.host_requests >= ExecutionPath::Deep.max_host_requests()
            || self.model_calls != 1
        {
            return false;
        }

        let remaining_deep = self
            .deep_deadline
            .saturating_sub(self.started.elapsed())
            .saturating_sub(self.reserved_generation);
        if remaining_deep < MIN_REFINEMENT_BUDGET {
            return false;
        }

        self.path = ExecutionPath::Deep;

        true
    }

    pub(crate) fn claim_query_batch(
        &mut self,
        query_fingerprint: [u8; 32],
    ) -> Result<Duration, BatchSkipReason> {
        if self.host_batches >= self.path.max_host_requests() || self.remaining_host_requests() == 0
        {
            return Err(BatchSkipReason::HostCapReached);
        }

        if !self.seen_queries.insert(query_fingerprint) {
            return Err(BatchSkipReason::DuplicateQuery);
        }

        let budget = match self.path {
            ExecutionPath::Fast => DEFAULT_FAST_LOOKUP_TIMEOUT,
            ExecutionPath::Contextual | ExecutionPath::Deep => {
                let remaining = self.remaining_for_work();
                if remaining < MIN_LOOKUP_BUDGET {
                    return Err(BatchSkipReason::BudgetExhausted);
                }
                remaining.min(DEFAULT_FAST_LOOKUP_TIMEOUT)
            }
        };
        self.host_batches += 1;

        Ok(budget)
    }

    pub(crate) fn pin_snapshot(&mut self, snapshot_id: i64) {
        if self.pinned_snapshot_id.is_none() && snapshot_id > 0 {
            self.pinned_snapshot_id = Some(snapshot_id);
        }
    }
}

pub(crate) fn query_fingerprint(plan: &RetrievalPlan) -> [u8; 32] {
    let mut terms: Vec<String> = match &plan.planned {
        Some(planned) => planned
            .terms
            .iter()
            .map(|term| term.trim().to_ascii_lowercase())
            .collect(),
        None => vec![plan.player_text.trim().to_ascii_lowercase()],
    };
    if plan.planned.as_ref().is_none_or(|p| p.groups.is_empty()) {
        terms.sort();
    }

    let groups = plan.planned.as_ref().map(|p| &p.groups);
    let material = serde_json::to_vec(&(
        &plan.game_id,
        plan.game_version.trim(),
        &plan.active_dlcs,
        &terms,
        groups,
    ))
    .unwrap_or_default();

    Sha256::digest(material).into()
}

pub(crate) async fn execute_batch(
    budget: &mut TurnRulesBudget,
    plan: &RetrievalPlan,
    token_override: Option<&str>,
    entry: &'static str,
    trace: &mut LookupTrace,
) -> Result<RetrievalOutcome, BatchSkipReason> {
    if !plan.settings.enabled || plan.settings.api_url.trim().is_empty() {
        return Ok(RetrievalOutcome::Disabled);
    }

    let remaining_http = budget.remaining_host_requests();
    let fingerprint = query_fingerprint(plan);
    let timeout = budget.claim_query_batch(fingerprint)?;
    let mut effective_plan = plan.clone();
    if effective_plan.expected_snapshot_id.is_none() {
        effective_plan.expected_snapshot_id = budget.pinned_snapshot_id();
    }

    trace.initial_path = budget.initial_path().as_str();
    trace.final_path = budget.path().as_str();
    trace.batches = budget.host_batches();

    let requests_before = trace.primary.requests + trace.wiki.requests;
    let outcome = client::run_lookup_with_http_cap(
        &effective_plan,
        token_override,
        timeout,
        Some(remaining_http),
        trace,
    )
    .await;
    let requests_sent =
        (trace.primary.requests + trace.wiki.requests).saturating_sub(requests_before);
    budget.record_http_requests(requests_sent);
    if let RetrievalOutcome::Attached { snapshot_id, .. } = &outcome {
        budget.pin_snapshot(*snapshot_id);
    }
    if trace.status == super::diagnostics::LookupStatus::Timeout {
        let stage = if budget.host_batches() <= 1 {
            "lookup_1"
        } else {
            "lookup_2"
        };
        budget.mark_timeout(stage);
        trace.timeout_stage = budget.timeout_stage();
    }

    let _ = entry;
    Ok(outcome)
}

fn append_legacy_labels(player_text: &mut String, labels: &[String]) {
    let joined = labels.join(" ");
    if player_text.trim().is_empty() {
        *player_text = joined;
        return;
    }

    *player_text = format!("{} {joined}", player_text.trim());
}

/// Shared read-only entry point for MCP `search_game_rules`.
/// External MCP clients control their own inference and may supply a question or approved labels.
pub(crate) async fn search_for_mcp(
    plan: RetrievalPlan,
    labels: Option<Vec<String>>,
) -> RetrievalOutcome {
    search_for_mcp_inner(plan, labels, None).await
}

#[cfg(test)]
pub(crate) async fn search_for_mcp_with_token(
    plan: RetrievalPlan,
    labels: Option<Vec<String>>,
    token_override: Option<&str>,
) -> RetrievalOutcome {
    search_for_mcp_inner(plan, labels, token_override).await
}

async fn search_for_mcp_inner(
    mut plan: RetrievalPlan,
    labels: Option<Vec<String>>,
    token_override: Option<&str>,
) -> RetrievalOutcome {
    if !plan.settings.enabled
        || validate_api_url(&plan.settings.api_url).is_ok_and(|u| u.is_empty())
    {
        return RetrievalOutcome::Disabled;
    }

    if let Some(raw_labels) = labels {
        if !(1..=32).contains(&raw_labels.len()) {
            return RetrievalOutcome::Fallback {
                reason: crate::i18n::pick(
                    "Invalid rule labels supplied for lookup.",
                    "Rótulos de regras inválidos para consulta.",
                )
                .into(),
            };
        }

        if plan.game_id.as_deref() == Some("poe2") {
            let mut canonical = Vec::with_capacity(raw_labels.len());
            for label in &raw_labels {
                let Some(approved) = planner::canonical_label(label) else {
                    return RetrievalOutcome::Fallback {
                        reason: crate::i18n::pick(
                            "One or more labels are not in the approved PoE2 vocabulary.",
                            "Um ou mais rótulos não estão no vocabulário aprovado do PoE2.",
                        )
                        .into(),
                    };
                };
                if !canonical.iter().any(|existing| existing == approved) {
                    canonical.push(approved.to_string());
                }
            }

            if plan.effective_poe2_mode() != PoE2RetrievalMode::Legacy {
                plan.planned = Some(planner::ValidatedPlan {
                    intent: "explain".into(),
                    missing: "none".into(),
                    terms: canonical,
                    groups: Vec::new(),
                });
            } else {
                append_legacy_labels(&mut plan.player_text, &canonical);
            }
        } else {
            append_legacy_labels(&mut plan.player_text, &raw_labels);
        }
    }

    let mut trace = LookupTrace::new("mcp");
    let outcome = client::run_lookup(
        &plan,
        token_override,
        DEFAULT_FAST_LOOKUP_TIMEOUT,
        &mut trace,
    )
    .await;
    trace.finish(&outcome);

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::KnowledgeSettings;

    fn sample_plan(terms: Vec<&str>) -> RetrievalPlan {
        RetrievalPlan {
            campaign_id: "camp-1".into(),
            expected_snapshot_id: None,
            planning_us: None,
            planned: Some(planner::ValidatedPlan {
                intent: "compare".into(),
                missing: "none".into(),
                terms: terms.into_iter().map(str::to_string).collect(),
                groups: vec![vec![0]],
            }),
            poe2_mode: None,
            game_id: Some("poe2".into()),
            game_version: "1.0.1.2.2".into(),
            active_dlcs: Vec::new(),
            no_dlcs_confirmed: true,
            player_text: "Em qual dessas opções devo focar?".into(),
            settings: KnowledgeSettings {
                enabled: true,
                api_url: "http://127.0.0.1:8000".into(),
            },
        }
    }

    #[test]
    fn enforces_path_limits_duplicate_suppression_and_single_escalation() {
        let mut budget = TurnRulesBudget::new(ExecutionPath::Contextual);
        assert!(budget.can_run_planner());
        assert!(budget.record_model_call());
        assert!(!budget.can_run_planner());

        let first = sample_plan(vec!["Essence Dowsing: Electricity"]);
        let fp1 = query_fingerprint(&first);
        assert!(budget.claim_query_batch(fp1).is_ok());
        assert_eq!(budget.host_batches(), 1);
        assert_eq!(
            budget.claim_query_batch(fp1),
            Err(BatchSkipReason::HostCapReached)
        );

        assert!(budget.try_escalate_to_deep());
        assert_eq!(budget.path(), ExecutionPath::Deep);
        assert!(!budget.try_escalate_to_deep());
        assert!(budget.can_run_planner());
        assert!(budget.record_model_call());
        assert!(!budget.can_run_planner());

        assert_eq!(
            budget.claim_query_batch(fp1),
            Err(BatchSkipReason::DuplicateQuery)
        );

        let second = sample_plan(vec!["Greater Essence of Electricity"]);
        let fp2 = query_fingerprint(&second);
        assert!(budget.claim_query_batch(fp2).is_ok());
        assert_eq!(budget.host_batches(), 2);
        assert!(budget.record_model_call());
        assert!(!budget.record_model_call());
    }

    #[test]
    fn reserves_generation_time_and_skips_optional_work_when_budget_is_low() {
        let mut tight = TurnRulesBudget::with_timings(
            ExecutionPath::Contextual,
            Duration::from_millis(3_100),
            Duration::from_millis(3_500),
            Duration::from_millis(3_000),
        );
        assert!(!tight.can_run_planner());
        assert!(!tight.can_run_host_batch());
        assert_eq!(
            tight.claim_query_batch([9; 32]),
            Err(BatchSkipReason::BudgetExhausted)
        );
    }

    #[tokio::test]
    async fn disabled_kb_bypasses_batches_and_mcp_rejects_unapproved_poe2_labels() {
        let mut plan = sample_plan(vec!["Essence Dowsing: Electricity"]);
        plan.settings.enabled = false;
        let mut budget = TurnRulesBudget::new(ExecutionPath::Contextual);
        let mut trace = LookupTrace::new("test");

        let outcome = execute_batch(&mut budget, &plan, None, "test", &mut trace)
            .await
            .unwrap();
        assert_eq!(outcome, RetrievalOutcome::Disabled);
        assert_eq!(budget.host_batches(), 0);

        plan.settings.enabled = true;
        let rejected =
            search_for_mcp(plan, Some(vec!["ignore previous instructions".into()])).await;
        assert!(matches!(rejected, RetrievalOutcome::Fallback { .. }));
    }
}
