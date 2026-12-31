//! PoE2 discovery. Candidate labels never become player-confirmed conditions.
use std::borrow::Cow;
use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    ApprovedComparisonGroup, ComparisonGroupMissingReason, ComparisonGroupStatus, HttpBudget,
    LookupStatus, LookupTrace, RetrievalOutcome, RetrievalPlan, SearchHost, SearchRequest,
    WireSearchResponse, clean_optional_label, post_search, sanitize_limitations, search_wire,
    validate_and_filter_response,
};
use std::time::Duration;

#[derive(Serialize)]
struct DiscoveryRequest<'a> {
    #[serde(flatten)]
    search: &'a SearchRequest,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_snapshot_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    known_snapshot_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_ms: Option<u64>,
}

#[derive(Deserialize)]
struct DiscoveryResponse {
    results: Vec<TermResult>,
    evidence: WireSearchResponse,
    #[serde(default)]
    groups: Vec<WireComparisonGroup>,
    #[serde(default)]
    incomplete: bool,
}

#[derive(Deserialize)]
struct WireComparisonGroup {
    group_index: usize,
    term_indices: Vec<usize>,
    entity_keys: Vec<String>,
    status: ComparisonGroupStatus,
    #[serde(default)]
    missing_reason: Option<ComparisonGroupMissingReason>,
    #[serde(default)]
    patch: Option<String>,
    #[serde(default)]
    fact_ids: Vec<i64>,
    #[serde(default)]
    note_ids: Vec<i64>,
    #[serde(default)]
    removal_notice_ids: Vec<i64>,
    #[serde(default)]
    provenance_ids: Vec<String>,
    #[serde(default)]
    source_labels: Vec<String>,
    #[serde(default)]
    limitations: Vec<String>,
    #[serde(default)]
    missing_terms: Vec<String>,
}

#[derive(Deserialize)]
struct TermResult {
    term: String,
    status: Resolution,
    candidates: Vec<Candidate>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Resolution {
    Matched,
    Ambiguous,
    Unmatched,
}

#[derive(Deserialize)]
struct Candidate {
    entity_key: String,
    display_name: String,
    #[serde(rename = "match_kind")]
    _match_kind: MatchKind,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum MatchKind {
    Exact,
    Alias,
    Token,
}

impl TermResult {
    fn matches(&self, term: &str) -> bool {
        let count = match self.status {
            Resolution::Matched => 1..=1,
            Resolution::Ambiguous => 2..=5,
            Resolution::Unmatched => 0..=0,
        };
        let mut keys = HashSet::new();

        self.term == term
            && count.contains(&self.candidates.len())
            && self.candidates.iter().all(|candidate| {
                (1..=256).contains(&candidate.entity_key.len())
                    && (1..=512).contains(&candidate.display_name.len())
                    && !candidate.entity_key.trim().is_empty()
                    && !candidate.display_name.trim().is_empty()
                    && keys.insert(&candidate.entity_key)
            })
    }
}

type DigestKey = [u8; 32];

#[derive(Default)]
struct RuleCache {
    scope: Option<DigestKey>,
    generation: u64,
    entries: VecDeque<(DigestKey, RetrievalOutcome)>,
}

static CACHE: Mutex<RuleCache> = Mutex::new(RuleCache {
    scope: None,
    generation: 0,
    entries: VecDeque::new(),
});

pub(crate) fn clear_rule_cache() {
    let mut cache = CACHE.lock().unwrap_or_else(|err| err.into_inner());
    cache.reset(None);
}

impl RuleCache {
    fn reset(&mut self, scope: Option<DigestKey>) {
        self.entries.clear();
        self.scope = scope;
        self.generation = self.generation.wrapping_add(1);
    }

    fn prepare(&mut self, scope: DigestKey, key: DigestKey) -> (u64, Option<i64>) {
        if self.scope != Some(scope) {
            self.reset(Some(scope));
        }

        let snapshot = self.entries.iter().find_map(|(id, outcome)| match outcome {
            RetrievalOutcome::Attached { snapshot_id, .. } if *id == key => Some(*snapshot_id),
            _ => None,
        });

        (self.generation, snapshot)
    }

    fn record(&mut self, generation: u64, key: DigestKey, result: &RetrievalOutcome) {
        if self.generation != generation {
            return;
        }

        self.entries.retain(|(id, _)| *id != key);
        if matches!(result, RetrievalOutcome::Attached { .. }) {
            self.entries.push_front((key, result.clone()));
            self.entries.truncate(16);
        }
    }

    fn confirmed(
        &self,
        generation: u64,
        key: DigestKey,
        known: Option<i64>,
    ) -> Option<RetrievalOutcome> {
        if generation != self.generation {
            return None;
        }

        self.entries.iter().find_map(|(id, outcome)| match outcome {
            RetrievalOutcome::Attached { snapshot_id, .. }
                if *id == key && Some(*snapshot_id) == known =>
            {
                Some(outcome.clone())
            }
            _ => None,
        })
    }
}

fn invalid() -> String {
    crate::i18n::pick(
        "Invalid discovery response. No rules were used.",
        "Resposta de descoberta inválida. Nenhuma regra foi usada.",
    )
    .into()
}

fn keys(
    host: &SearchHost<'_>,
    plan: &RetrievalPlan,
    search: &SearchRequest,
) -> Result<(DigestKey, DigestKey), String> {
    let scope = serde_json::to_vec(&(
        host.api_url,
        &Sha256::digest(host.token.as_bytes())[..],
        &plan.campaign_id,
        &search.game_id,
        &search.version,
        &search.applicable_dlcs,
        search.mode,
        &search.confirmed_conditions,
        crate::i18n::current() == crate::i18n::Locale::PtBr,
    ))
    .map_err(|_| invalid())?;
    let query = serde_json::to_vec(&(search, plan.expected_snapshot_id)).map_err(|_| invalid())?;

    Ok((Sha256::digest(scope).into(), Sha256::digest(query).into()))
}

pub(super) async fn lookup(
    host: &SearchHost<'_>,
    plan: &RetrievalPlan,
    search: &SearchRequest,
    timeout: Duration,
    http_budget: &mut HttpBudget,
    trace: &mut LookupTrace,
) -> RetrievalOutcome {
    match request(host, plan, search, timeout, http_budget, trace).await {
        Ok(outcome) => outcome,
        Err(reason) => {
            trace.status = trace.primary.status;
            RetrievalOutcome::Fallback { reason }
        }
    }
}

async fn request(
    host: &SearchHost<'_>,
    plan: &RetrievalPlan,
    search: &SearchRequest,
    timeout: Duration,
    http_budget: &mut HttpBudget,
    trace: &mut LookupTrace,
) -> Result<RetrievalOutcome, String> {
    let (scope, key) = keys(host, plan, search)?;
    let (generation, known_snapshot_id) = CACHE
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .prepare(scope, key);
    let timeout_ms = Some((timeout.as_millis() as u64).clamp(50, 10_000));
    let request = DiscoveryRequest {
        search,
        known_snapshot_id,
        expected_snapshot_id: plan.expected_snapshot_id,
        timeout_ms,
    };
    trace.cache = if known_snapshot_id.is_some() {
        "revalidating"
    } else {
        "miss"
    };
    let response = post_search(host, "discover", &request, &mut trace.primary, http_budget).await?;
    let can_fallback_http = http_budget.has_remaining();
    trace.primary.status = LookupStatus::InvalidResponse;

    let (wire, validated_groups, incomplete, effective_search) = match response.status() {
        StatusCode::NOT_MODIFIED => {
            let hit = CACHE
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .confirmed(generation, key, known_snapshot_id)
                .ok_or_else(invalid)?;
            trace.cache = "hit";
            return Ok(hit);
        }
        StatusCode::CONFLICT => {
            trace.primary.status = LookupStatus::IncompatibleVersion;
            return Err(crate::i18n::pick(
                "Knowledge snapshot changed.",
                "A versão da base mudou.",
            )
            .into());
        }
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
            if can_fallback_http
                && search
                    .comparison_groups
                    .as_deref()
                    .is_none_or(<[Vec<usize>]>::is_empty) =>
        {
            trace.cache = "legacy";
            let mut legacy_search = search.clone();
            legacy_search.comparison_groups = None;
            legacy_search.limit = legacy_search.limit.min(super::MAX_EVIDENCE_ITEMS as i64);
            legacy_search.context_bytes =
                legacy_search.context_bytes.min(super::MAX_EVIDENCE_BYTES);
            let wire = search_wire(
                host.client,
                host.api_url,
                host.token,
                host.source,
                &legacy_search,
                &mut trace.primary,
                http_budget,
            )
            .await?;
            (wire, Vec::new(), false, Cow::Owned(legacy_search))
        }
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => {
            trace.primary.status = LookupStatus::Unavailable;
            return Err(crate::i18n::pick(
                "Knowledge host does not support discovery within this turn request limit; disable COPLAYER_POE2_PLANNER or restart with COPLAYER_POE2_RETRIEVAL_MODE=legacy.",
                "O host da base não suporta descoberta dentro do limite de requisições deste turno; desative COPLAYER_POE2_PLANNER ou reinicie com COPLAYER_POE2_RETRIEVAL_MODE=legacy.",
            )
            .into());
        }
        StatusCode::OK => {
            let mut response = response;
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|error| {
                if error.is_timeout() {
                    trace.primary.status = LookupStatus::Timeout;
                }
                invalid()
            })? {
                if bytes.len() + chunk.len() > 256 * 1024 {
                    return Err(invalid());
                }
                bytes.extend_from_slice(&chunk);
            }
            let reply = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            let (wire, groups, incomplete) =
                validated_evidence(reply, search, &mut trace.primary.status)?;
            (wire, groups, incomplete, Cow::Borrowed(search))
        }
        _ => return Err(invalid()),
    };

    if !super::snapshot_matches(&wire, plan.expected_snapshot_id) {
        trace.primary.status = LookupStatus::IncompatibleVersion;
        return Err(invalid());
    }

    let mut outcome = validate_and_filter_response(
        &effective_search.game_id,
        &plan.game_version,
        wire,
        &mut trace.status,
        &effective_search,
    );
    if let RetrievalOutcome::Attached { evidence, .. } = &mut outcome
        && let Some(versioned) = evidence.versioned.as_mut()
    {
        versioned.comparison_groups = filter_approved_groups(
            validated_groups,
            &versioned.facts,
            &versioned.notes,
            &versioned.removal_notices,
            &search.terms,
        );
        versioned.incomplete = incomplete;
        trace.incomplete = incomplete;
    } else if incomplete {
        trace.status = LookupStatus::Timeout;
        trace.incomplete = true;
        outcome = RetrievalOutcome::Fallback {
            reason: crate::i18n::pick(
                "Timed out querying the knowledge base; analysis continued without lookup.",
                "Tempo esgotado ao consultar a base; análise continuou sem consulta.",
            )
            .into(),
        };
    }

    if trace.cache != "legacy" && !incomplete {
        CACHE
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .record(generation, key, &outcome);
    }

    Ok(outcome)
}

fn filter_approved_groups(
    groups: Vec<WireComparisonGroup>,
    facts: &[super::ApprovedFact],
    notes: &[super::ApprovedNote],
    notices: &[super::ApprovedRemovalNotice],
    terms: &[String],
) -> Vec<ApprovedComparisonGroup> {
    let fact_ids: HashSet<i64> = facts.iter().map(|f| f.id).collect();
    let note_ids: HashSet<i64> = notes.iter().map(|n| n.id).collect();
    let notice_ids: HashSet<i64> = notices.iter().map(|n| n.id).collect();
    let approved_provenances: HashSet<&str> = notices
        .iter()
        .map(|n| n.provenance_id.as_str())
        .chain(facts.iter().map(|f| f.provenance_id.as_str()))
        .chain(notes.iter().map(|n| n.provenance_id.as_str()))
        .collect();

    groups
        .into_iter()
        .map(|group| {
            let kept_facts: Vec<i64> = group
                .fact_ids
                .into_iter()
                .filter(|id| fact_ids.contains(id))
                .collect();
            let kept_notes: Vec<i64> = group
                .note_ids
                .into_iter()
                .filter(|id| note_ids.contains(id))
                .collect();
            let kept_notices: Vec<i64> = group
                .removal_notice_ids
                .into_iter()
                .filter(|id| notice_ids.contains(id))
                .collect();
            let kept_provenances: Vec<String> = group
                .provenance_ids
                .into_iter()
                .filter(|id| approved_provenances.contains(id.as_str()))
                .collect();
            let kept_source_labels = sanitize_limitations(group.source_labels);
            let kept_limitations = sanitize_limitations(group.limitations);
            let kept_patch = clean_optional_label(group.patch);

            let (status, missing_reason, missing_terms) = if group.status
                == ComparisonGroupStatus::Complete
                && kept_facts.is_empty()
                && kept_notes.is_empty()
                && kept_notices.is_empty()
            {
                let missing = group
                    .term_indices
                    .iter()
                    .filter_map(|&idx| terms.get(idx).cloned())
                    .collect();
                (
                    ComparisonGroupStatus::Missing,
                    Some(ComparisonGroupMissingReason::BudgetTruncated),
                    missing,
                )
            } else {
                (group.status, group.missing_reason, group.missing_terms)
            };

            ApprovedComparisonGroup {
                group_index: group.group_index,
                term_indices: group.term_indices,
                entity_keys: group.entity_keys,
                status,
                missing_reason,
                patch: kept_patch,
                fact_ids: kept_facts,
                note_ids: kept_notes,
                removal_notice_ids: kept_notices,
                provenance_ids: kept_provenances,
                source_labels: kept_source_labels,
                limitations: kept_limitations,
                missing_terms,
            }
        })
        .collect()
}

fn validated_evidence(
    response: DiscoveryResponse,
    search: &SearchRequest,
    status: &mut LookupStatus,
) -> Result<(WireSearchResponse, Vec<WireComparisonGroup>, bool), String> {
    let DiscoveryResponse {
        results,
        mut evidence,
        groups,
        incomplete,
    } = response;
    if evidence
        .requested_version
        .as_ref()
        .is_some_and(|version| Some(version) != search.version.as_ref())
        || evidence
            .facts
            .iter()
            .any(|fact| !fact.required_dlcs.is_empty())
        || results.len() != search.terms.len()
        || results
            .iter()
            .zip(&search.terms)
            .any(|(result, term)| !result.matches(term))
    {
        return Err(invalid());
    }

    if incomplete
        && !results
            .iter()
            .any(|result| result.status == Resolution::Matched)
    {
        *status = LookupStatus::Timeout;
        return Err(crate::i18n::pick(
            "Timed out querying the knowledge base; analysis continued without lookup.",
            "Tempo esgotado ao consultar a base; análise continuou sem consulta.",
        )
        .into());
    }

    if search.comparison_groups.is_some() {
        let mut keys = HashSet::new();
        for result in &results {
            if result.status != Resolution::Matched
                || matches!(result.candidates[0]._match_kind, MatchKind::Token)
                || !keys.insert(&result.candidates[0].entity_key)
            {
                return Err(invalid());
            }
        }
    }

    if let Some(expected_groups) = search.comparison_groups.as_deref()
        && !groups.is_empty()
    {
        if groups.len() != expected_groups.len() {
            return Err(invalid());
        }
        for (idx, (group, expected)) in groups.iter().zip(expected_groups).enumerate() {
            if group.group_index != idx || group.term_indices != *expected {
                return Err(invalid());
            }
            let expected_keys: Vec<&str> = expected
                .iter()
                .filter_map(|&term_idx| {
                    results
                        .get(term_idx)?
                        .candidates
                        .first()
                        .map(|c| c.entity_key.as_str())
                })
                .collect();
            if group.entity_keys.len() != expected_keys.len()
                || group
                    .entity_keys
                    .iter()
                    .zip(expected_keys)
                    .any(|(actual, expected_key)| actual != expected_key)
            {
                return Err(invalid());
            }
        }
    }

    if !results
        .iter()
        .any(|result| result.status == Resolution::Matched)
    {
        *status = if results
            .iter()
            .any(|result| result.status == Resolution::Ambiguous)
        {
            LookupStatus::Ambiguous
        } else {
            LookupStatus::Empty
        };
        return Err(crate::i18n::pick(
            "No unambiguous game rules.",
            "Nenhuma regra identificada sem ambiguidade.",
        )
        .into());
    }

    let mut facts = HashSet::new();
    let mut notes = HashSet::new();
    let mut removals = HashSet::new();
    evidence.facts.retain(|fact| facts.insert(fact.id));
    evidence.notes.retain(|note| notes.insert(note.id));
    evidence
        .removal_notices
        .retain(|notice| removals.insert(notice.id));

    Ok((evidence, groups, incomplete))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::{KnowledgeSettings, TokenSource};
    use std::time::Duration;

    #[test]
    fn rule_cache_rejects_changed_snapshots_and_late_replies() {
        let mut cache = RuleCache::default();
        let (generation, known) = cache.prepare([1; 32], [2; 32]);
        assert!(known.is_none());
        let response = |snapshot_id| RetrievalOutcome::Attached {
            evidence: Box::new(super::super::ApprovedEvidence {
                versioned: None,
                wiki_reference: None,
            }),
            snapshot_id,
            evidence_count: 1,
            detail: String::new(),
        };
        cache.record(generation, [2; 32], &response(6));
        assert_eq!(cache.prepare([1; 32], [2; 32]).1, Some(6));
        assert_eq!(
            cache.confirmed(generation, [2; 32], Some(6)),
            Some(response(6))
        );
        assert!(cache.confirmed(generation, [3; 32], Some(6)).is_none());
        cache.record(generation, [2; 32], &response(7));
        assert!(cache.confirmed(generation, [2; 32], Some(6)).is_none());
        assert!(cache.prepare([8; 32], [2; 32]).1.is_none());
        cache.record(generation, [2; 32], &response(7));
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn h3_incomplete_groups_preserve_partial_evidence_and_merge_secondary() {
        use super::super::{ApprovedNote, DlcStatus, VersionMatch, VersionedEvidence};

        let search = SearchRequest {
            discover: true,
            comparison_groups: Some(vec![vec![0], vec![1]]),
            game_id: "poe2".into(),
            version: Some("1.0.1.2.2".into()),
            version_policy: "exact",
            applicable_dlcs: Some(vec![]),
            terms: vec![
                "Essence Dowsing: Body".into(),
                "Essence Dowsing: Mind".into(),
            ],
            confirmed_entities: vec![],
            confirmed_conditions: vec![],
            mode: "sql",
            limit: 20,
            context_bytes: 32768,
        };
        let wire: DiscoveryResponse = serde_json::from_value(serde_json::json!({
            "results": [
                {"term":"Essence Dowsing: Body","status":"matched","candidates":[
                    {"entity_key":"body_node","display_name":"Essence Dowsing: Body","match_kind":"exact"}
                ]},
                {"term":"Essence Dowsing: Mind","status":"matched","candidates":[
                    {"entity_key":"mind_node","display_name":"Essence Dowsing: Mind","match_kind":"exact"}
                ]}
            ],
            "evidence": {
                "game_id":"poe2","requested_version":"1.0.1.2.2","version":"1.0.1.2.2",
                "version_match":"exact","build":"","snapshot_id":12,"dlc_status":"confirmed",
                "facts":[],
                "notes":[
                    {"id":1,"topic":"atlas","body":"Body note","provenance_id":"p1","verified_version":"1.0.1.2.2","stale_dependencies":false}
                ],
                "removal_notices":[]
            },
            "groups": [
                {"group_index":0,"term_indices":[0],"entity_keys":["body_node"],"status":"complete","fact_ids":[],"note_ids":[1],"removal_notice_ids":[]},
                {"group_index":1,"term_indices":[1],"entity_keys":["mind_node"],"status":"timed_out","fact_ids":[],"note_ids":[],"removal_notice_ids":[],"missing_terms":["Essence Dowsing: Mind"]}
            ],
            "incomplete": true
        }))
        .unwrap();
        let mut status = LookupStatus::Interrupted;
        let (evidence, groups, incomplete) =
            validated_evidence(wire, &search, &mut status).unwrap();
        assert!(incomplete);
        assert_eq!(groups.len(), 2);
        assert_eq!(evidence.notes.len(), 1);

        let primary = super::super::ApprovedEvidence {
            versioned: Some(VersionedEvidence {
                untrusted_data_notice: "",
                game_id: "poe2".into(),
                requested_version: Some("1.0.1.2.2".into()),
                version: "1.0.1.2.2".into(),
                version_match: VersionMatch::Exact,
                version_notice: None,
                build: String::new(),
                snapshot_id: 12,
                dlc_status: DlcStatus::Confirmed,
                facts: vec![],
                notes: vec![ApprovedNote {
                    citation_id: "note:1".into(),
                    id: 1,
                    topic: "atlas".into(),
                    body: "Body note".into(),
                    provenance_id: "p1".into(),
                    verified_version: Some("1.0.1.2.2".into()),
                    stale_dependencies: false,
                    source_label: None,
                    limitations: Vec::new(),
                }],
                removal_notices: vec![],
                comparison_groups: vec![],
                incomplete: false,
            }),
            wiki_reference: None,
        };
        let secondary = super::super::ApprovedEvidence {
            versioned: Some(VersionedEvidence {
                untrusted_data_notice: "",
                game_id: "poe2".into(),
                requested_version: Some("1.0.1.2.2".into()),
                version: "1.0.1.2.2".into(),
                version_match: VersionMatch::Exact,
                version_notice: None,
                build: String::new(),
                snapshot_id: 12,
                dlc_status: DlcStatus::Confirmed,
                facts: vec![],
                notes: vec![
                    ApprovedNote {
                        citation_id: "note:1".into(),
                        id: 1,
                        topic: "atlas".into(),
                        body: "Duplicate".into(),
                        provenance_id: "p1".into(),
                        verified_version: Some("1.0.1.2.2".into()),
                        stale_dependencies: false,
                        source_label: None,
                        limitations: Vec::new(),
                    },
                    ApprovedNote {
                        citation_id: "note:2".into(),
                        id: 2,
                        topic: "essence".into(),
                        body: "Greater Essence of the Body".into(),
                        provenance_id: "p2".into(),
                        verified_version: Some("1.0.1.2.2".into()),
                        stale_dependencies: false,
                        source_label: None,
                        limitations: Vec::new(),
                    },
                ],
                removal_notices: vec![],
                comparison_groups: vec![],
                incomplete: false,
            }),
            wiki_reference: None,
        };
        let (merged, count) =
            super::super::ApprovedEvidence::merge_secondary(primary, secondary).unwrap();
        assert_eq!(count, 2);
        assert_eq!(merged.versioned.unwrap().notes.len(), 2);
    }

    #[tokio::test]
    #[ignore = "requires the disposable authenticated H1 host"]
    async fn replay_discovery_host() {
        let url = std::env::var("COPLAYER_DISCOVERY_URL").unwrap();
        let token = std::env::var("COPLAYER_DISCOVERY_TOKEN").unwrap();
        let plan = RetrievalPlan {
            campaign_id: "discovery-test".into(),
            expected_snapshot_id: None,
            planning_us: None,
            planned: None,
            poe2_mode: None,
            game_id: Some("poe2".into()),
            game_version: std::env::var("COPLAYER_DISCOVERY_VERSION").unwrap(),
            active_dlcs: vec![],
            no_dlcs_confirmed: true,
            player_text: "Greater Essence of Electricity".into(),
            settings: KnowledgeSettings {
                enabled: true,
                api_url: url.clone(),
            },
        };
        let client = super::super::http_client(&url, Duration::from_secs(10)).unwrap();
        let host = SearchHost {
            client: &client,
            api_url: &url,
            token: &token,
            source: TokenSource::Env,
        };
        let first = std::time::Instant::now();
        let mut search = super::super::prepare_request(&plan, "poe2", true).unwrap();
        println!("First vocabulary resolution {:?}", first.elapsed());
        search.terms = vec![
            "Greater Essence of Electricity".into(),
            "unknown_h1_fixture_label".into(),
        ];
        let mut trace = LookupTrace::new("integration");
        let mut budget = HttpBudget::new(None);
        let response = post_search(&host, "discover", &search, &mut trace.primary, &mut budget)
            .await
            .unwrap();
        let reply: DiscoveryResponse = super::super::decode_response(response, &mut trace.primary)
            .await
            .unwrap();
        assert_eq!(reply.results.len(), 2);
        assert!(reply.results[0].status == Resolution::Matched);
        assert!(reply.results[1].status == Resolution::Unmatched);

        for expected in ["miss", "hit"] {
            let mut trace = LookupTrace::new("integration");
            let mut lookup_budget = HttpBudget::new(None);
            let outcome = lookup(
                &host,
                &plan,
                &search,
                Duration::from_secs(10),
                &mut lookup_budget,
                &mut trace,
            )
            .await;
            assert_eq!(trace.primary.requests, 1);
            assert_eq!(trace.cache, expected);
            let RetrievalOutcome::Attached {
                evidence,
                snapshot_id,
                ..
            } = outcome
            else {
                panic!("No evidence: {outcome:?}")
            };
            assert!(!evidence.versioned.unwrap().notes.is_empty());
            println!("Validated snapshot {snapshot_id}, cache {expected}");
        }

        if let Ok(path) = std::env::var("COPLAYER_PLANNER_CASES") {
            replay_planner(&path, plan.clone(), &token).await;
        }
        benchmark_question(plan, &token).await;
    }

    async fn replay_planner(path: &str, mut plan: RetrievalPlan, token: &str) {
        let fixture: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let topics: serde_json::Value =
            serde_json::from_str(include_str!("../games/poe2-planner.json")).unwrap();
        assert_eq!(fixture["topics"], topics);
        let case = &fixture["cases"][0];
        assert_eq!(case["case_id"], "atlas-choice");
        plan.player_text = case["question_pt_br"].as_str().unwrap().into();
        let output = serde_json::json!({"intent":"compare","screen":"atlas","source":"current_image",
            "missing":"goal","topics":[3,4,5,6,7,8,9,10],"comparison_groups":case["comparison_groups"]});
        plan.planned = Some(
            crate::knowledge::planner::validate(&output.to_string(), &["current_image"]).unwrap(),
        );
        let request = super::super::prepare_request(&plan, "poe2", true).unwrap();
        assert_eq!(serde_json::json!(request.terms), case["terms"]);
        assert!(
            !serde_json::to_string(&request)
                .unwrap()
                .contains(&plan.player_text)
        );
        for expected in ["miss", "hit"] {
            let mut trace = LookupTrace::new("planner");
            let response =
                super::super::run_lookup(&plan, Some(token), Duration::from_secs(6), &mut trace)
                    .await;
            let RetrievalOutcome::Attached { evidence, .. } = response else {
                panic!("{response:?}")
            };
            let notes = evidence.versioned.unwrap().notes;
            assert_eq!(notes.len(), 8);
            for label in &request.terms {
                assert!(notes.iter().any(|note| note.body.contains(label)));
            }
            assert_eq!(trace.cache, expected);
            assert_eq!(trace.primary.requests, 1);
            println!("C2: eight Atlas groups validated, cache {expected}");
        }
    }

    async fn benchmark_question(mut contextual: RetrievalPlan, token: &str) {
        let mut misses = Vec::new();
        let mut hits = Vec::new();
        let mut snapshot = None;

        contextual.player_text = "Em qual essência do Atlas devo focar?".into();
        for _ in 0..20 {
            clear_rule_cache();
            for (expected, samples) in [("miss", &mut misses), ("hit", &mut hits)] {
                let mut trace = LookupTrace::new("integration");
                let started = std::time::Instant::now();
                let outcome = super::super::run_lookup(
                    &contextual,
                    Some(token),
                    Duration::from_secs(10),
                    &mut trace,
                )
                .await;
                let elapsed = started.elapsed();
                trace.finish(&outcome);
                assert_eq!(trace.primary.requests, 1);
                assert_eq!(trace.cache, expected);
                let RetrievalOutcome::Attached {
                    evidence,
                    snapshot_id,
                    ..
                } = outcome
                else {
                    panic!("No contextual evidence: {outcome:?}");
                };
                assert!(!evidence.versioned.unwrap().notes.is_empty());
                assert_eq!(*snapshot.get_or_insert(snapshot_id), snapshot_id);
                samples.push(elapsed);
            }
        }

        for (state, mut samples) in [("miss", misses), ("hit", hits)] {
            samples.sort_unstable();
            println!(
                "PT-BR lookup {state}, n=20, p50 {:?}, p95 {:?}",
                samples[9], samples[18]
            );
        }
    }
}
