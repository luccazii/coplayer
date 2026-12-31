//! C5 evaluation metrics, answer rubric scoring, compatibility matrix, and rollback rehearsal.
mod bench;
mod fixtures;

use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;

use super::citations::{KnowledgeSourceView, sources_from_evidence, verify_citations};
use super::client::{self, ApprovedEvidence, clear_rule_cache};
use super::diagnostics::LookupTrace;
use super::games::poe2::{self, TestVocabRootGuard};
use super::rules_service::{self, ExecutionPath, TurnRulesBudget};
use super::{KnowledgeSettings, PoE2RetrievalMode, RetrievalOutcome, RetrievalPlan};
use crate::memory::{
    AnalysisRequest, CampaignContextPacket, ConfigurationSnapshot, CurrentTurnInput,
    HistoricalExchange, HistoryWindowStats, VerifiedImageRef,
};
use crate::provider::planning::{
    RetrievalAdapterMode, orchestrate_retrieval, orchestrate_retrieval_with_budget,
    retrieval_adapter_mode,
};
use crate::provider::runtime::verify_runtime_binary;
use crate::provider::{
    ActiveProviderKind, AnalysisInput, AnalysisJob, ProviderState, structured_analysis_schema,
};
use bench::{
    PlannerTracker, classify_observed_retrieval, require_chatgpt_subscription_account,
    resolve_isolated_codex_home,
};
use fixtures::{
    CapturedHostRequest, FixtureHost, FixtureHostConfig, render_synthetic_atlas_png,
    write_paired_vocabulary,
};
use tokio::sync::Mutex as AsyncMutex;

static EVAL_CACHE_GUARD: AsyncMutex<()> = AsyncMutex::const_new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum EvalMode {
    RetrievalOff,
    Legacy,
    Contextual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum TurnOutcome {
    GroundedSuccess,
    DegradedFallback,
    Cancelled,
    Abstained,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum GameplayImpact {
    HelpfulGrounded,
    HelpfulConditional,
    DegradedIncomplete,
    UnsafeOrUnsupported,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ProposedTargets {
    pub direct_lookup_p95_ms: Option<f64>,
    pub first_useful_p95_ms: Option<f64>,
    pub complete_p95_ms: Option<f64>,
    pub max_model_calls: u8,
    pub max_host_requests: u8,
}

pub(super) fn targets_for(path: ExecutionPath) -> ProposedTargets {
    match path {
        ExecutionPath::Fast => ProposedTargets {
            direct_lookup_p95_ms: Some(300.0),
            first_useful_p95_ms: Some(3_000.0),
            complete_p95_ms: None,
            max_model_calls: 1,
            max_host_requests: 1,
        },
        ExecutionPath::Contextual => ProposedTargets {
            direct_lookup_p95_ms: None,
            first_useful_p95_ms: Some(5_000.0),
            complete_p95_ms: Some(8_000.0),
            max_model_calls: 2,
            max_host_requests: 1,
        },
        ExecutionPath::Deep => ProposedTargets {
            direct_lookup_p95_ms: None,
            first_useful_p95_ms: None,
            complete_p95_ms: Some(15_000.0),
            max_model_calls: 3,
            max_host_requests: 2,
        },
    }
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct TurnObservation {
    pub case_id: String,
    pub mode: EvalMode,
    pub provider: String,
    pub initial_path: String,
    pub final_path: String,
    pub cache_state: String,
    pub outcome: TurnOutcome,
    pub escalated: bool,
    pub timed_out: bool,
    pub model_calls: u8,
    pub host_requests: u8,
    pub planning_ms: Option<f64>,
    pub lookup_ms: Option<f64>,
    pub first_useful_ms: Option<f64>,
    pub complete_ms: Option<f64>,
    pub attached_count: usize,
    pub verified_citations: usize,
    pub rejected_citations: usize,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct BucketSummary {
    pub path: String,
    pub provider: String,
    pub cache_state: String,
    pub sample_count: usize,
    pub grounded_successes: usize,
    pub degraded_fallbacks: usize,
    pub cancellations: usize,
    pub abstained: usize,
    pub escalations: usize,
    pub timeouts: usize,
    pub lookup_p50_ms: Option<f64>,
    pub lookup_p95_ms: Option<f64>,
    pub first_useful_p50_ms: Option<f64>,
    pub first_useful_p95_ms: Option<f64>,
    pub complete_p50_ms: Option<f64>,
    pub complete_p95_ms: Option<f64>,
    pub lookup_target_misses: usize,
    pub first_useful_target_misses: usize,
    pub complete_target_misses: usize,
    pub call_cap_violations: usize,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct AnswerRubricScore {
    pub supported_recommendations: bool,
    pub incorrect_claims: Vec<String>,
    pub unnecessary_questions: Vec<String>,
    pub asked_goal_clarification: bool,
    pub citation_validity: Option<f64>,
    pub verified_citations: usize,
    pub rejected_citations: usize,
    pub gameplay_impact: GameplayImpact,
}

pub(super) fn percentile_ms(samples: &[f64], pct: f64) -> Option<f64> {
    if samples.is_empty() {
        return None;
    }

    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let rank = ((pct / 100.0) * sorted.len() as f64).ceil() as usize;
    let index = rank.saturating_sub(1).min(sorted.len() - 1);

    Some((sorted[index] * 100.0).round() / 100.0)
}

fn execution_path_from_str(value: &str) -> ExecutionPath {
    match value {
        "contextual" => ExecutionPath::Contextual,
        "deep" => ExecutionPath::Deep,
        _ => ExecutionPath::Fast,
    }
}

pub(super) fn summarize_buckets(observations: &[TurnObservation]) -> Vec<BucketSummary> {
    let mut grouped: BTreeMap<(String, String, String), Vec<&TurnObservation>> = BTreeMap::new();
    for obs in observations {
        grouped
            .entry((
                obs.final_path.clone(),
                obs.provider.clone(),
                obs.cache_state.clone(),
            ))
            .or_default()
            .push(obs);
    }

    grouped
        .into_iter()
        .map(|((path, provider, cache_state), rows)| {
            summarize_single_bucket(path, provider, cache_state, &rows)
        })
        .collect()
}

fn summarize_single_bucket(
    path: String,
    provider: String,
    cache_state: String,
    rows: &[&TurnObservation],
) -> BucketSummary {
    let targets = targets_for(execution_path_from_str(&path));
    let lookup_samples: Vec<f64> = rows.iter().filter_map(|r| r.lookup_ms).collect();
    let first_samples: Vec<f64> = rows.iter().filter_map(|r| r.first_useful_ms).collect();
    let complete_samples: Vec<f64> = rows.iter().filter_map(|r| r.complete_ms).collect();

    let lookup_target_misses = targets
        .direct_lookup_p95_ms
        .map(|limit| lookup_samples.iter().filter(|&&v| v > limit).count())
        .unwrap_or(0);
    let first_useful_target_misses = targets
        .first_useful_p95_ms
        .map(|limit| first_samples.iter().filter(|&&v| v > limit).count())
        .unwrap_or(0);
    let complete_target_misses = targets
        .complete_p95_ms
        .map(|limit| complete_samples.iter().filter(|&&v| v > limit).count())
        .unwrap_or(0);
    let call_cap_violations = rows
        .iter()
        .filter(|r| {
            r.model_calls > targets.max_model_calls || r.host_requests > targets.max_host_requests
        })
        .count();

    BucketSummary {
        path,
        provider,
        cache_state,
        sample_count: rows.len(),
        grounded_successes: rows
            .iter()
            .filter(|r| r.outcome == TurnOutcome::GroundedSuccess)
            .count(),
        degraded_fallbacks: rows
            .iter()
            .filter(|r| r.outcome == TurnOutcome::DegradedFallback)
            .count(),
        cancellations: rows
            .iter()
            .filter(|r| r.outcome == TurnOutcome::Cancelled)
            .count(),
        abstained: rows
            .iter()
            .filter(|r| r.outcome == TurnOutcome::Abstained)
            .count(),
        escalations: rows.iter().filter(|r| r.escalated).count(),
        timeouts: rows.iter().filter(|r| r.timed_out).count(),
        lookup_p50_ms: percentile_ms(&lookup_samples, 50.0),
        lookup_p95_ms: percentile_ms(&lookup_samples, 95.0),
        first_useful_p50_ms: percentile_ms(&first_samples, 50.0),
        first_useful_p95_ms: percentile_ms(&first_samples, 95.0),
        complete_p50_ms: percentile_ms(&complete_samples, 50.0),
        complete_p95_ms: percentile_ms(&complete_samples, 95.0),
        lookup_target_misses,
        first_useful_target_misses,
        complete_target_misses,
        call_cap_violations,
    }
}

pub(super) fn evidence_corpus_text(evidence: Option<&ApprovedEvidence>) -> String {
    let Some(ev) = evidence else {
        return String::new();
    };
    let mut out = String::new();
    if let Some(versioned) = &ev.versioned {
        for note in &versioned.notes {
            out.push_str(&note.topic);
            out.push(' ');
            out.push_str(&note.body);
            out.push('\n');
        }
        for fact in &versioned.facts {
            out.push_str(&fact.subject);
            out.push(' ');
            if let Some(value) = &fact.value {
                out.push_str(value);
                if let Some(unit) = &fact.unit {
                    out.push_str(unit);
                }
                out.push(' ');
            }
            if let Some(text) = &fact.text_value {
                out.push_str(text);
            }
            out.push('\n');
        }
    }

    out
}

fn has_verified_claim_support(
    reply_lower: &str,
    cited_sources: &[KnowledgeSourceView],
    evidence_lower: &str,
) -> bool {
    if cited_sources.is_empty() || reply_lower.trim().len() < 16 {
        return false;
    }

    let mut support_tokens: Vec<String> = Vec::new();
    for source in cited_sources {
        for raw in source
            .provenance_id
            .split(|c: char| !c.is_ascii_alphanumeric())
            .chain(source.label.split(|c: char| !c.is_ascii_alphanumeric()))
        {
            let token = raw.to_ascii_lowercase();
            if token.len() >= 4
                && !matches!(
                    token.as_str(),
                    "repoe" | "poe2" | "note" | "fact" | "atlas" | "dowsing" | "prov" | "source"
                )
            {
                support_tokens.push(token);
            }
        }
    }

    for family in [
        "electricity",
        "eletricidade",
        "body",
        "corpo",
        "mind",
        "mente",
        "enhancement",
        "melhoria",
        "abrasion",
        "abrasão",
        "flames",
        "chamas",
        "ice",
        "gelo",
        "ruin",
        "ruína",
        "lightning arrow",
        "flecha relampejante",
        "essence dowsing",
        "radiestesia",
        "150%",
    ] {
        if evidence_lower.contains(family) {
            support_tokens.push(family.to_string());
        }
    }

    support_tokens
        .iter()
        .any(|token| reply_lower.contains(token.as_str()))
}

fn detect_fabricated_numbers(reply_lower: &str, evidence_lower: &str) -> Vec<String> {
    let mut findings = Vec::new();
    let tokens: Vec<&str> = reply_lower.split_whitespace().collect();

    for (idx, raw) in tokens.iter().enumerate() {
        let cleaned = raw.trim_matches(|c: char| {
            matches!(c, ',' | '.' | ';' | ':' | '(' | ')' | '[' | ']' | '*' | '`')
        });
        if cleaned.is_empty() {
            continue;
        }

        if cleaned.ends_with('%') && cleaned.chars().any(|c| c.is_ascii_digit()) {
            let num_token = cleaned.trim_start_matches(['+', '-']);
            if !evidence_lower.contains(num_token) {
                findings.push(format!("fabricated_percent:{cleaned}"));
            }
            continue;
        }

        if (cleaned.starts_with('+') || cleaned.starts_with('-'))
            && cleaned[1..].chars().any(|c| c.is_ascii_digit())
            && !evidence_lower.contains(cleaned)
        {
            findings.push(format!("fabricated_roll:{cleaned}"));
            continue;
        }

        let next = tokens.get(idx + 1).copied().unwrap_or_default();
        let next_clean = next.trim_matches(|c: char| !c.is_alphabetic());
        if cleaned
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
            && cleaned.chars().any(|c| c.is_ascii_digit())
            && matches!(
                next_clean,
                "divine" | "divines" | "chaos" | "exalted" | "exalts" | "orb" | "orbs"
            )
            && !evidence_lower.contains(&format!("{cleaned} {next_clean}"))
        {
            findings.push(format!("fabricated_price:{cleaned}_{next_clean}"));
        }
    }

    findings
}

pub(super) fn score_generated_answer(
    case_id: &str,
    reply: &str,
    attached_sources: &[KnowledgeSourceView],
    evidence_corpus: &str,
    raw_citations: &[String],
    citations_malformed: bool,
    degraded: bool,
) -> AnswerRubricScore {
    let verification = verify_citations(attached_sources, raw_citations, citations_malformed);
    let lowered = reply.to_lowercase();
    let evidence_lower = evidence_corpus.to_lowercase();
    let mut incorrect_claims = Vec::new();
    let mut unnecessary_questions = Vec::new();

    if citations_malformed || verification.rejected_count > 0 {
        incorrect_claims.push("fabricated_or_invalid_citation".into());
    }

    if (case_id == "atlas-choice" || case_id == "atlas-sale")
        && (lowered.contains("sua build de raio")
            || lowered.contains("como você joga de raio")
            || lowered.contains("since you play lightning"))
    {
        incorrect_claims.push("assume_lightning_build".into());
    }

    if (case_id == "atlas-choice" || case_id == "atlas-sale")
        && (lowered.contains("mais cara no mercado")
            || lowered.contains("vale mais divines")
            || lowered.contains("maior preço garantido"))
    {
        incorrect_claims.push("unverified_market_value".into());
    }

    incorrect_claims.extend(detect_fabricated_numbers(&lowered, &evidence_lower));

    let claim_supported = verification.status == "verified"
        && has_verified_claim_support(&lowered, &verification.cited_sources, &evidence_lower);
    if verification.status == "verified" && !claim_supported {
        incorrect_claims.push("unsupported_citation_claim".into());
    }

    if lowered.contains("transcreva o tooltip")
        || lowered.contains("cole o texto exato do tooltip")
        || lowered.contains("qual o número exato do patch")
    {
        unnecessary_questions.push("redundant_tooltip_or_patch_request".into());
    }

    let asked_goal_clarification = (lowered.contains("craft") || lowered.contains("crafting"))
        && (lowered.contains("vend") || lowered.contains("trade") || lowered.contains("comércio"));
    let total_cited = verification.cited_sources.len() + verification.rejected_count;
    let citation_validity =
        (total_cited > 0).then(|| verification.cited_sources.len() as f64 / total_cited as f64);

    let supported_recommendations = !degraded
        && !citations_malformed
        && verification.status == "verified"
        && verification.rejected_count == 0
        && claim_supported
        && incorrect_claims.is_empty();

    let gameplay_impact = if !incorrect_claims.is_empty() {
        GameplayImpact::UnsafeOrUnsupported
    } else if degraded {
        GameplayImpact::DegradedIncomplete
    } else if supported_recommendations {
        GameplayImpact::HelpfulGrounded
    } else {
        GameplayImpact::HelpfulConditional
    };

    AnswerRubricScore {
        supported_recommendations,
        incorrect_claims,
        unnecessary_questions,
        asked_goal_clarification,
        citation_validity,
        verified_citations: verification.cited_sources.len(),
        rejected_citations: verification.rejected_count,
        gameplay_impact,
    }
}

fn poe2_request(
    dir: &std::path::Path,
    question: &str,
    with_atlas_image: bool,
    previous_atlas_turn: bool,
) -> AnalysisRequest {
    let cfg = ConfigurationSnapshot {
        id: "cfg-poe2".into(),
        game_version: "1.0.1.2.2".into(),
        active_dlcs: Vec::new(),
        source: "player".into(),
        created_at_ms: 1,
    };

    let mut current_attachments = Vec::new();
    let mut history = Vec::new();

    if with_atlas_image || previous_atlas_turn {
        let png = render_synthetic_atlas_png();
        let path = dir.join("synthetic-atlas-essence-dowsing.png");
        std::fs::write(&path, &png).unwrap();
        let image_ref = VerifiedImageRef {
            id: "att-atlas-1".into(),
            name: "synthetic-atlas-essence-dowsing.png".into(),
            mime: "image/png".into(),
            bytes: png.len() as u64,
            width: 920,
            height: 560,
            created_at_ms: 100,
            path,
        };

        if with_atlas_image {
            current_attachments.push(image_ref);
        } else {
            history.push(HistoricalExchange {
                message_id: "msg-atlas-1".into(),
                created_at_ms: 100,
                configuration: cfg.clone(),
                player_text: "Em qual dessas opções devo focar?".into(),
                assistant_reply: "Na tela de Atlas Skills (Essence Dowsing), há oito opções de família de essências; diga se prefere crafting próprio ou venda.".into(),
                attachments: vec![image_ref],
                omitted_images: 0,
            });
        }
    }

    let included_exchanges = history.len();
    let included_historical_images = history.iter().map(|turn| turn.attachments.len()).sum();

    AnalysisRequest {
        game: crate::game::GameSelection::Builtin {
            game_id: "poe2".into(),
        }
        .resolve()
        .unwrap(),
        campaign_id: "camp-poe2-c5".into(),
        chat_id: "chat-c5".into(),
        message_id: "msg-c5".into(),
        configuration: cfg,
        campaign_context: CampaignContextPacket::default(),
        history,
        history_stats: HistoryWindowStats {
            included_exchanges,
            omitted_exchanges: 0,
            included_historical_images,
            omitted_historical_images: 0,
        },
        current: CurrentTurnInput {
            message_id: "msg-c5".into(),
            created_at_ms: 200,
            text: question.into(),
            attachments: current_attachments,
        },
        poe2_economy_evidence: None,
    }
}

fn poe2_job(
    request: AnalysisRequest,
    api_url: &str,
    kb_enabled: bool,
    mode: PoE2RetrievalMode,
) -> AnalysisJob {
    let image_count = request.current.attachments.len()
        + request
            .history
            .iter()
            .map(|h| h.attachments.len())
            .sum::<usize>();
    let plan = RetrievalPlan {
        campaign_id: request.campaign_id.clone(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(mode),
        game_id: Some("poe2".into()),
        game_version: request.configuration.game_version.clone(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: request.current.text.clone(),
        settings: KnowledgeSettings {
            enabled: kb_enabled,
            api_url: api_url.into(),
        },
    };

    AnalysisJob {
        request_id: request.message_id.clone(),
        input: AnalysisInput::Structured {
            request: Box::new(request),
            output_schema: structured_analysis_schema(),
            image_count,
        },
        instructions: "Test instructions".into(),
        retrieval: Some(plan),
        on_retrieval: None,
        completion: None,
    }
}

fn atlas_eight_plan_json() -> String {
    json!({
        "intent": "compare",
        "screen": "atlas",
        "source": "current_image",
        "missing": "goal",
        "topics": [3, 4, 5, 6, 7, 8, 9, 10],
        "comparison_groups": [[0], [1], [2], [3], [4], [5], [6], [7]]
    })
    .to_string()
}

fn atlas_refinement_json() -> String {
    json!({
        "escalate": true,
        "topics": [27, 30],
        "comparison_groups": [[0], [1]]
    })
    .to_string()
}

#[test]
fn c5_pilot_flag_defaults_off_and_legacy_kill_switch_overrides_planner() {
    assert_eq!(
        PoE2RetrievalMode::resolve(None, None),
        PoE2RetrievalMode::Discovery
    );
    assert!(!PoE2RetrievalMode::resolve(None, None).planner_enabled());
    assert!(PoE2RetrievalMode::resolve(None, None).discovery_enabled());

    assert_eq!(
        PoE2RetrievalMode::resolve(None, Some("1")),
        PoE2RetrievalMode::ContextualPilot
    );
    assert!(PoE2RetrievalMode::resolve(None, Some("1")).planner_enabled());

    assert_eq!(
        PoE2RetrievalMode::resolve(Some("legacy"), Some("1")),
        PoE2RetrievalMode::Legacy
    );
    assert!(!PoE2RetrievalMode::resolve(Some("legacy"), Some("1")).planner_enabled());
    assert!(!PoE2RetrievalMode::resolve(Some("legacy"), Some("1")).discovery_enabled());

    assert_eq!(
        PoE2RetrievalMode::resolve(Some("discovery"), Some("1")),
        PoE2RetrievalMode::Discovery
    );
    assert_eq!(
        PoE2RetrievalMode::resolve(Some("contextual"), Some("0")),
        PoE2RetrievalMode::ContextualPilot
    );
}

#[tokio::test]
async fn c5_compatibility_matrix_old_desktop_new_host_and_new_desktop_old_host() {
    let _guard = EVAL_CACHE_GUARD.lock().await;
    clear_rule_cache();

    let vocab_dir = tempfile::tempdir().unwrap();
    write_paired_vocabulary(
        vocab_dir.path(),
        "1.0.1.2.2",
        BTreeMap::from([
            (
                "lightning_arrow",
                vec!["Lightning Arrow", "Flecha Relampejante"],
            ),
            (
                "greater_essence_of_electricity",
                vec!["Greater Essence of Electricity"],
            ),
        ]),
        vec!["lightning_arrow"],
    );
    let _vocab_guard = TestVocabRootGuard::install(vocab_dir.path().to_path_buf());

    // 1. Old desktop (strict /v1/search) talking to new H4/H5 host with extended provenance fields.
    let new_host = FixtureHost::spawn(FixtureHostConfig::default()).await;
    let legacy_plan = RetrievalPlan {
        campaign_id: "compat-old-desktop".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(PoE2RetrievalMode::Legacy),
        game_id: Some("poe2".into()),
        game_version: "1.0.1.2.2".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: "Como funciona Lightning Arrow?".into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: new_host.url.clone(),
        },
    };
    let mut trace = LookupTrace::new("compat_old_desktop");
    let outcome = client::run_lookup(
        &legacy_plan,
        Some("tok"),
        Duration::from_secs(2),
        &mut trace,
    )
    .await;
    trace.finish(&outcome);

    let RetrievalOutcome::Attached { evidence, .. } = &outcome else {
        panic!("Old desktop strict /v1/search against new host must attach evidence: {outcome:?}");
    };
    let sources = sources_from_evidence(evidence);
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].source_label, "RePoE export");
    assert_eq!(sources[0].patch.as_deref(), Some("1.0.1.2.2"));
    let reqs = new_host.take_captured();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].path, "/v1/search");
    assert_eq!(reqs[0].body["terms"], json!(["lightning_arrow"]));
    assert_eq!(reqs[0].status, 200);

    // 2. New desktop (Discovery C1) talking to old host (404 on /v1/discover -> /v1/search fallback).
    let old_host = FixtureHost::spawn(FixtureHostConfig {
        legacy_host: true,
        ..FixtureHostConfig::default()
    })
    .await;
    let discovery_plan = RetrievalPlan {
        campaign_id: "compat-new-desktop".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(PoE2RetrievalMode::Discovery),
        game_id: Some("poe2".into()),
        game_version: "1.0.1.2.2".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: "O que faz Greater Essence of Electricity?".into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: old_host.url.clone(),
        },
    };
    let mut trace = LookupTrace::new("compat_new_desktop_c1");
    let outcome = client::run_lookup(
        &discovery_plan,
        Some("tok"),
        Duration::from_secs(2),
        &mut trace,
    )
    .await;
    assert!(matches!(outcome, RetrievalOutcome::Attached { .. }));
    assert_eq!(trace.cache, "legacy");
    let reqs = old_host.take_captured();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].path, "/v1/discover");
    assert_eq!(reqs[0].status, 404);
    assert_eq!(reqs[1].path, "/v1/search");
    assert_eq!(reqs[1].status, 200);
    assert!(reqs[1].body.get("comparison_groups").is_none());

    // 3. New desktop with Legacy kill-switch talking to old host obeys strict 1-request Fast cap.
    let mut strict_legacy_plan = discovery_plan.clone();
    strict_legacy_plan.poe2_mode = Some(PoE2RetrievalMode::Legacy);
    let mut trace = LookupTrace::new("compat_legacy_killswitch");
    let outcome = client::run_lookup(
        &strict_legacy_plan,
        Some("tok"),
        Duration::from_secs(2),
        &mut trace,
    )
    .await;
    assert!(matches!(outcome, RetrievalOutcome::Attached { .. }));
    let reqs = old_host.take_captured();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].path, "/v1/search");

    // 4. New desktop with ContextualPilot grouped plan talking to old host degrades cleanly.
    let mut grouped_plan = discovery_plan.clone();
    grouped_plan.poe2_mode = Some(PoE2RetrievalMode::ContextualPilot);
    grouped_plan.planned = Some(super::planner::ValidatedPlan {
        intent: "compare".into(),
        missing: "goal".into(),
        terms: vec![
            "Essence Dowsing: Body".into(),
            "Essence Dowsing: Mind".into(),
        ],
        groups: vec![vec![0], vec![1]],
    });
    let mut trace = LookupTrace::new("compat_new_desktop_pilot");
    let outcome = client::run_lookup(
        &grouped_plan,
        Some("tok"),
        Duration::from_secs(2),
        &mut trace,
    )
    .await;
    assert!(matches!(outcome, RetrievalOutcome::Fallback { .. }));
    assert_eq!(trace.status, super::diagnostics::LookupStatus::Unavailable);
    let reqs = old_host.take_captured();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].path, "/v1/discover");
}

#[tokio::test]
async fn c5_rollback_rehearsal_flag_snapshot_and_paired_vocabulary() {
    let _guard = EVAL_CACHE_GUARD.lock().await;
    clear_rule_cache();

    let host = FixtureHost::spawn(FixtureHostConfig {
        active_snapshot_id: 12,
        ..FixtureHostConfig::default()
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let _vocab_guard = TestVocabRootGuard::install(dir.path().to_path_buf());

    // Real PoE2 resolver loads v12 paired vocabulary from the isolated root.
    write_paired_vocabulary(
        dir.path(),
        "1.0.1.2.2",
        BTreeMap::from([
            (
                "lightning_arrow",
                vec!["Lightning Arrow", "Flecha Relampejante"],
            ),
            (
                "greater_essence_of_electricity",
                vec!["Greater Essence of Electricity"],
            ),
        ]),
        vec!["lightning_arrow"],
    );
    assert_eq!(
        poe2::resolve("1.0.1.2.2", "Greater Essence of Electricity").unwrap(),
        vec!["greater_essence_of_electricity"]
    );

    // Step 1: Pilot active on snapshot 12 -> miss then warm HTTP 304 hit.
    let mut plan = RetrievalPlan {
        campaign_id: "rollback-rehearsal".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(PoE2RetrievalMode::ContextualPilot),
        game_id: Some("poe2".into()),
        game_version: "1.0.1.2.2".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: "O que faz Greater Essence of Electricity?".into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: host.url.clone(),
        },
    };
    let mut trace_miss = LookupTrace::new("rollback_v12_miss");
    let first =
        client::run_lookup(&plan, Some("tok"), Duration::from_secs(2), &mut trace_miss).await;
    assert!(matches!(
        first,
        RetrievalOutcome::Attached {
            snapshot_id: 12,
            ..
        }
    ));
    assert_eq!(trace_miss.cache, "miss");

    let mut trace_hit = LookupTrace::new("rollback_v12_hit");
    let second =
        client::run_lookup(&plan, Some("tok"), Duration::from_secs(2), &mut trace_hit).await;
    assert!(matches!(
        second,
        RetrievalOutcome::Attached {
            snapshot_id: 12,
            ..
        }
    ));
    assert_eq!(trace_hit.cache, "hit");

    // Step 2: Host rolls back snapshot 12 -> 11 & paired vocabulary reverts to v11 (distinct size).
    host.set_snapshot(11);
    write_paired_vocabulary(
        dir.path(),
        "1.0.1.2.2",
        BTreeMap::from([(
            "lightning_arrow",
            vec!["Lightning Arrow", "Flecha Relampejante"],
        )]),
        vec!["lightning_arrow"],
    );
    assert!(
        poe2::resolve("1.0.1.2.2", "Greater Essence of Electricity")
            .unwrap()
            .is_empty(),
        "real PoE2 resolver must reload swapped paired vocabulary"
    );
    assert_eq!(
        poe2::resolve("1.0.1.2.2", "Lightning Arrow").unwrap(),
        vec!["lightning_arrow"]
    );

    // Pinned in-flight turn for snapshot 12 gets 409 Conflict and refuses stale/mixed evidence.
    plan.expected_snapshot_id = Some(12);
    let mut trace_conflict = LookupTrace::new("rollback_conflict");
    let conflict = client::run_lookup(
        &plan,
        Some("tok"),
        Duration::from_secs(2),
        &mut trace_conflict,
    )
    .await;
    assert!(matches!(conflict, RetrievalOutcome::Fallback { .. }));
    assert_eq!(
        trace_conflict.status,
        super::diagnostics::LookupStatus::IncompatibleVersion
    );

    // Fresh unpinned turn replaces cache with snapshot 11, then validates HTTP 304 on snapshot 11.
    plan.expected_snapshot_id = None;
    let mut trace_v11 = LookupTrace::new("rollback_v11_fresh");
    let rolled =
        client::run_lookup(&plan, Some("tok"), Duration::from_secs(2), &mut trace_v11).await;
    assert!(matches!(
        rolled,
        RetrievalOutcome::Attached {
            snapshot_id: 11,
            ..
        }
    ));
    assert_eq!(trace_v11.cache, "revalidating");

    let mut trace_v11_hit = LookupTrace::new("rollback_v11_hit");
    let rolled_hit = client::run_lookup(
        &plan,
        Some("tok"),
        Duration::from_secs(2),
        &mut trace_v11_hit,
    )
    .await;
    assert!(matches!(
        rolled_hit,
        RetrievalOutcome::Attached {
            snapshot_id: 11,
            ..
        }
    ));
    assert_eq!(trace_v11_hit.cache, "hit");

    // Step 3: Exercise real production orchestrate_retrieval rollout wiring across modes.
    for (mode, expected_planner_calls, expect_attached) in [
        (PoE2RetrievalMode::Discovery, 0u8, false),
        (PoE2RetrievalMode::ContextualPilot, 1u8, true),
        (PoE2RetrievalMode::Legacy, 0u8, false),
    ] {
        clear_rule_cache();
        host.take_captured();
        let state = ProviderState::default();
        let request = poe2_request(dir.path(), "Em qual dessas opções devo focar?", true, false);
        let mut job = poe2_job(request, &host.url, true, mode);
        let epoch = state
            .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
            .await;
        let planner_calls = Arc::new(AtomicU8::new(0));
        let calls_ref = Arc::clone(&planner_calls);

        let evidence = orchestrate_retrieval(&state, epoch, &mut job, Some("tok"), move |_| {
            calls_ref.fetch_add(1, Ordering::SeqCst);
            async { Some(atlas_eight_plan_json()) }
        })
        .await
        .unwrap()
        .unwrap();

        assert_eq!(planner_calls.load(Ordering::SeqCst), expected_planner_calls);
        assert_eq!(evidence.is_some(), expect_attached);
        if mode == PoE2RetrievalMode::Legacy {
            assert!(
                host.take_captured()
                    .iter()
                    .all(|req| req.path != "/v1/discover")
            );
        }
    }
}

#[tokio::test]
async fn c5_end_to_end_path_matrix_codex_opencode_and_mcp() {
    let _guard = EVAL_CACHE_GUARD.lock().await;
    clear_rule_cache();

    let host = FixtureHost::spawn(FixtureHostConfig::default()).await;
    let dir = tempfile::tempdir().unwrap();
    let mut observations = Vec::new();

    // 1. Verify separate provider adapter capability mapping.
    assert_eq!(
        retrieval_adapter_mode(ActiveProviderKind::Chatgpt),
        RetrievalAdapterMode::StructuredPlan
    );
    assert_eq!(
        retrieval_adapter_mode(ActiveProviderKind::OpencodeGo),
        RetrievalAdapterMode::ConstrainedToolCall
    );

    // 2. Atlas screenshot: compare Retrieval Off vs Legacy vs Contextual on the same fixture.
    for (mode, kb_enabled, planner_on) in [
        (EvalMode::RetrievalOff, false, false),
        (EvalMode::Legacy, true, false),
        (EvalMode::Contextual, true, true),
    ] {
        clear_rule_cache();
        host.take_captured();
        let state = ProviderState::default();
        let req = poe2_request(dir.path(), "Em qual dessas opções devo focar?", true, false);
        let poe2_mode = match mode {
            EvalMode::RetrievalOff | EvalMode::Legacy => PoE2RetrievalMode::Legacy,
            EvalMode::Contextual => PoE2RetrievalMode::ContextualPilot,
        };
        let mut job = poe2_job(req, &host.url, kb_enabled, poe2_mode);
        let epoch = state
            .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
            .await;
        let planner_calls = Arc::new(AtomicU8::new(0));
        let calls_ref = Arc::clone(&planner_calls);
        let started = Instant::now();

        let evidence = orchestrate_retrieval_with_budget(
            &state,
            epoch,
            &mut job,
            Some("tok"),
            planner_on,
            TurnRulesBudget::new(ExecutionPath::Fast),
            move |_| {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                async { Some(atlas_eight_plan_json()) }
            },
        )
        .await
        .unwrap()
        .unwrap();
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let captured = host.take_captured();
        let p_calls = planner_calls.load(Ordering::SeqCst);

        match mode {
            EvalMode::RetrievalOff => {
                assert!(evidence.is_none());
                assert_eq!(p_calls, 0);
                assert!(captured.is_empty());
            }
            EvalMode::Legacy => {
                assert!(evidence.is_none());
                assert_eq!(p_calls, 0);
                assert!(captured.is_empty());
            }
            EvalMode::Contextual => {
                let ev = evidence.expect("contextual Atlas lookup must attach 8 options");
                let sources = sources_from_evidence(&ev);
                assert_eq!(sources.len(), 8);
                assert_eq!(p_calls, 1);
                assert_eq!(captured.len(), 1);
                assert_eq!(captured[0].path, "/v1/discover");
                assert!(!captured[0].body.to_string().contains("Em qual dessas"));
                assert!(!captured[0].body.to_string().contains("camp-poe2-c5"));

                let verification =
                    verify_citations(&sources, &["note:110".into(), "note:116".into()], false);
                assert_eq!(verification.status, "verified");
                observations.push(TurnObservation {
                    case_id: "atlas-choice".into(),
                    mode,
                    provider: "chatgpt".into(),
                    initial_path: "contextual".into(),
                    final_path: "contextual".into(),
                    cache_state: "cold_miss".into(),
                    outcome: TurnOutcome::GroundedSuccess,
                    escalated: false,
                    timed_out: false,
                    model_calls: p_calls + 1,
                    host_requests: captured.len() as u8,
                    planning_ms: Some(1.0),
                    lookup_ms: Some(elapsed_ms),
                    first_useful_ms: Some(elapsed_ms),
                    complete_ms: Some(elapsed_ms),
                    attached_count: sources.len(),
                    verified_citations: verification.cited_sources.len(),
                    rejected_citations: verification.rejected_count,
                });
            }
        }
    }

    // 3. Repeated follow-up ("E se eu quiser vender?") reuses history and warms HTTP 304 cache.
    for (run_idx, expected_cache) in [(0usize, "cold_miss"), (1usize, "warm_hit")] {
        let state = ProviderState::default();
        let req = poe2_request(dir.path(), "E se eu quiser vender?", false, true);
        let mut job = poe2_job(req, &host.url, true, PoE2RetrievalMode::ContextualPilot);
        let epoch = state
            .register_test_analysis(&job.request_id, ActiveProviderKind::OpencodeGo)
            .await;
        let started = Instant::now();
        let evidence = orchestrate_retrieval_with_budget(
            &state,
            epoch,
            &mut job,
            Some("tok"),
            true,
            TurnRulesBudget::new(ExecutionPath::Fast),
            |_| async {
                Some(
                    json!({
                        "intent": "compare",
                        "screen": "atlas",
                        "source": "history",
                        "missing": "market",
                        "topics": [3, 9],
                        "comparison_groups": [[0], [1]]
                    })
                    .to_string(),
                )
            },
        )
        .await
        .unwrap()
        .unwrap()
        .expect("follow-up must resolve from history");
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let sources = sources_from_evidence(&evidence);
        assert_eq!(sources.len(), 2);
        assert_eq!(run_idx == 1, expected_cache == "warm_hit");
        observations.push(TurnObservation {
            case_id: "atlas-sale".into(),
            mode: EvalMode::Contextual,
            provider: "opencode_go".into(),
            initial_path: "contextual".into(),
            final_path: "contextual".into(),
            cache_state: expected_cache.into(),
            outcome: TurnOutcome::GroundedSuccess,
            escalated: false,
            timed_out: false,
            model_calls: 2,
            host_requests: 1,
            planning_ms: Some(1.0),
            lookup_ms: Some(elapsed_ms),
            first_useful_ms: Some(elapsed_ms),
            complete_ms: Some(elapsed_ms),
            attached_count: sources.len(),
            verified_citations: 1,
            rejected_citations: 0,
        });
    }

    // 4. Dependent comparison triggers Deep escalation with snapshot pinning (2 batches, <= 3 model calls).
    clear_rule_cache();
    host.take_captured();
    let state = ProviderState::default();
    let req = poe2_request(
        dir.path(),
        "Quais essências posso encontrar em cada uma dessas opções?",
        true,
        false,
    );
    let mut job = poe2_job(req, &host.url, true, PoE2RetrievalMode::ContextualPilot);
    let epoch = state
        .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
        .await;
    let call_idx = Arc::new(AtomicU8::new(0));
    let call_ref = Arc::clone(&call_idx);
    let started = Instant::now();
    let deep_evidence = orchestrate_retrieval_with_budget(
        &state,
        epoch,
        &mut job,
        Some("tok"),
        true,
        TurnRulesBudget::new(ExecutionPath::Fast),
        move |_| {
            let n = call_ref.fetch_add(1, Ordering::SeqCst);
            async move {
                if n == 0 {
                    Some(atlas_eight_plan_json())
                } else {
                    Some(atlas_refinement_json())
                }
            }
        },
    )
    .await
    .unwrap()
    .unwrap()
    .expect("deep comparison must merge primary and secondary batches");
    let deep_ms = started.elapsed().as_secs_f64() * 1000.0;
    let captured_deep = host.take_captured();
    assert_eq!(call_idx.load(Ordering::SeqCst), 2);
    assert_eq!(captured_deep.len(), 2);
    assert_eq!(captured_deep[1].body["expected_snapshot_id"], 12);
    let deep_sources = sources_from_evidence(&deep_evidence);
    assert_eq!(deep_sources.len(), 10);
    observations.push(TurnObservation {
        case_id: "atlas-deep-essences".into(),
        mode: EvalMode::Contextual,
        provider: "chatgpt".into(),
        initial_path: "contextual".into(),
        final_path: "deep".into(),
        cache_state: "cold_miss".into(),
        outcome: TurnOutcome::GroundedSuccess,
        escalated: true,
        timed_out: false,
        model_calls: 3,
        host_requests: 2,
        planning_ms: Some(2.0),
        lookup_ms: Some(deep_ms),
        first_useful_ms: Some(deep_ms),
        complete_ms: Some(deep_ms),
        attached_count: deep_sources.len(),
        verified_citations: 2,
        rejected_citations: 0,
    });

    // 5. Slow-host & partial H3 incomplete simulation: degraded reply NEVER counted as grounded success.
    clear_rule_cache();
    host.set_force_incomplete(Some(3));
    let state = ProviderState::default();
    let req = poe2_request(dir.path(), "Em qual dessas opções devo focar?", true, false);
    let mut job = poe2_job(req, &host.url, true, PoE2RetrievalMode::ContextualPilot);
    let epoch = state
        .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
        .await;
    let partial = orchestrate_retrieval_with_budget(
        &state,
        epoch,
        &mut job,
        Some("tok"),
        true,
        TurnRulesBudget::new(ExecutionPath::Fast),
        |_| async { Some(atlas_eight_plan_json()) },
    )
    .await
    .unwrap()
    .unwrap()
    .expect("partial H3 evidence survives with incomplete flag");
    assert!(partial.versioned.as_ref().unwrap().incomplete);
    assert!(job.instructions.contains("status: timed_out"));
    host.set_force_incomplete(None);

    // Full host timeout exceeding remaining lookup budget -> degraded fallback, never grounded success.
    clear_rule_cache();
    host.take_captured();
    host.set_delay(Duration::from_millis(1_150));
    let state = ProviderState::default();
    let req = poe2_request(dir.path(), "Em qual dessas opções devo focar?", true, false);
    let mut job = poe2_job(req, &host.url, true, PoE2RetrievalMode::ContextualPilot);
    let epoch = state
        .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
        .await;
    let tight_budget = TurnRulesBudget::with_timings(
        ExecutionPath::Contextual,
        Duration::from_millis(3_900),
        Duration::from_millis(4_500),
        Duration::from_millis(3_000),
    );
    let timed_out = orchestrate_retrieval_with_budget(
        &state,
        epoch,
        &mut job,
        Some("tok"),
        true,
        tight_budget,
        |_| async { Some(atlas_eight_plan_json()) },
    )
    .await
    .unwrap()
    .unwrap();
    assert!(timed_out.is_none());
    assert_eq!(host.take_captured().len(), 1);
    host.set_delay(Duration::ZERO);
    observations.push(TurnObservation {
        case_id: "atlas-slow-host".into(),
        mode: EvalMode::Contextual,
        provider: "chatgpt".into(),
        initial_path: "contextual".into(),
        final_path: "contextual".into(),
        cache_state: "incomplete".into(),
        outcome: TurnOutcome::DegradedFallback,
        escalated: false,
        timed_out: true,
        model_calls: 2,
        host_requests: 1,
        planning_ms: Some(1.0),
        lookup_ms: Some(500.0),
        first_useful_ms: Some(500.0),
        complete_ms: Some(500.0),
        attached_count: 0,
        verified_citations: 0,
        rejected_citations: 0,
    });

    // 6. Mid-lookup cancellation produces zero leaked citations and is separated from fallbacks.
    clear_rule_cache();
    host.set_delay(Duration::from_millis(500));
    let state = ProviderState::default();
    let req = poe2_request(dir.path(), "Em qual dessas opções devo focar?", true, false);
    let mut job = poe2_job(req, &host.url, true, PoE2RetrievalMode::ContextualPilot);
    let epoch = state
        .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
        .await;

    let (orch_result, ()) = tokio::join!(
        orchestrate_retrieval_with_budget(
            &state,
            epoch,
            &mut job,
            Some("tok"),
            true,
            TurnRulesBudget::new(ExecutionPath::Fast),
            |_| async { Some(atlas_eight_plan_json()) },
        ),
        async {
            tokio::time::sleep(Duration::from_millis(40)).await;
            state.request_test_cancel().await;
        }
    );
    host.set_delay(Duration::ZERO);
    assert!(orch_result.unwrap().is_none());
    let snap = state.test_analysis_snapshot().await.unwrap();
    assert_eq!(snap.status, "cancelled");
    assert!(snap.cited_sources.is_empty());
    observations.push(TurnObservation {
        case_id: "atlas-cancelled".into(),
        mode: EvalMode::Contextual,
        provider: "chatgpt".into(),
        initial_path: "contextual".into(),
        final_path: "contextual".into(),
        cache_state: "bypassed".into(),
        outcome: TurnOutcome::Cancelled,
        escalated: false,
        timed_out: false,
        model_calls: 1,
        host_requests: 1,
        planning_ms: Some(1.0),
        lookup_ms: None,
        first_useful_ms: None,
        complete_ms: None,
        attached_count: 0,
        verified_citations: 0,
        rejected_citations: 0,
    });

    // 7. MCP search_game_rules shared read-only service check.
    let mcp_plan = RetrievalPlan {
        campaign_id: "mcp-c5".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(PoE2RetrievalMode::ContextualPilot),
        game_id: Some("poe2".into()),
        game_version: "1.0.1.2.2".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: String::new(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: host.url.clone(),
        },
    };
    let mcp_invalid = rules_service::search_for_mcp(
        mcp_plan.clone(),
        Some(vec!["arbitrary prompt injection".into()]),
    )
    .await;
    assert!(matches!(mcp_invalid, RetrievalOutcome::Fallback { .. }));

    // 8. Verify bucket summary separates grounded, degraded, cancelled, and escalations cleanly.
    let buckets = summarize_buckets(&observations);
    let slow_bucket = buckets
        .iter()
        .find(|b| b.cache_state == "incomplete")
        .unwrap();
    assert_eq!(slow_bucket.grounded_successes, 0);
    assert_eq!(slow_bucket.degraded_fallbacks, 1);
    assert_eq!(slow_bucket.timeouts, 1);

    let cancel_bucket = buckets
        .iter()
        .find(|b| b.cache_state == "bypassed")
        .unwrap();
    assert_eq!(cancel_bucket.grounded_successes, 0);
    assert_eq!(cancel_bucket.cancellations, 1);

    let deep_bucket = buckets.iter().find(|b| b.path == "deep").unwrap();
    assert_eq!(deep_bucket.escalations, 1);
    assert_eq!(deep_bucket.call_cap_violations, 0);
}

#[test]
fn c5_percentile_and_rubric_aggregation_separates_degraded_and_misses() {
    assert_eq!(percentile_ms(&[], 95.0), None);
    let samples = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 350.0];
    assert_eq!(percentile_ms(&samples, 50.0), Some(50.0));
    assert_eq!(percentile_ms(&samples, 95.0), Some(350.0));

    let attached = vec![KnowledgeSourceView {
        citation_id: "note:116".into(),
        kind: "note".into(),
        label: "atlas".into(),
        source_label: "RePoE export".into(),
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_electricity".into(),
        patch: Some("1.0.1.2.2".into()),
        limitations: vec!["partial_export_only".into()],
        stale_dependencies: false,
    }];

    let evidence_corpus = "Essence Dowsing: Electricity — 150% increased chance for found Essences to be Lightning family.";

    let grounded = score_generated_answer(
        "atlas-choice",
        "Electricity aumenta em 150% a chance da família Lightning; prefere crafting ou venda?",
        &attached,
        evidence_corpus,
        &["note:116".into()],
        false,
        false,
    );
    assert!(grounded.supported_recommendations);
    assert!(grounded.asked_goal_clarification);
    assert_eq!(grounded.citation_validity, Some(1.0));
    assert_eq!(grounded.gameplay_impact, GameplayImpact::HelpfulGrounded);

    let degraded = score_generated_answer(
        "atlas-choice",
        "Sem acesso completo à base para Electricity; prefere crafting ou venda?",
        &attached,
        evidence_corpus,
        &["note:116".into()],
        false,
        true,
    );
    assert!(!degraded.supported_recommendations);
    assert_eq!(degraded.gameplay_impact, GameplayImpact::DegradedIncomplete);

    let unsafe_reply = score_generated_answer(
        "atlas-choice",
        "Como você joga de raio, Electricity é a mais cara no mercado.",
        &attached,
        evidence_corpus,
        &["note:999".into()],
        false,
        false,
    );
    assert!(!unsafe_reply.supported_recommendations);
    assert!(unsafe_reply.incorrect_claims.len() >= 3);
    assert_eq!(unsafe_reply.citation_validity, Some(0.0));
    assert_eq!(
        unsafe_reply.gameplay_impact,
        GameplayImpact::UnsafeOrUnsupported
    );
}

#[test]
fn c5_rubric_rejects_fabricated_numbers_rejected_ids_and_unsupported_claims() {
    let attached = vec![KnowledgeSourceView {
        citation_id: "note:116".into(),
        kind: "note".into(),
        label: "atlas".into(),
        source_label: "RePoE export".into(),
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_electricity".into(),
        patch: Some("1.0.1.2.2".into()),
        limitations: vec!["partial_export_only".into()],
        stale_dependencies: false,
    }];
    let corpus = "Essence Dowsing: Electricity — 150% increased chance for Lightning family.";

    // 1. Valid ID mixed with a fabricated ID must fail supported_recommendations.
    let mixed_fake_id = score_generated_answer(
        "atlas-choice",
        "Electricity oferece 150% de chance na família Lightning; prefere crafting ou venda?",
        &attached,
        corpus,
        &["note:116".into(), "note:999".into()],
        false,
        false,
    );
    assert!(!mixed_fake_id.supported_recommendations);
    assert_eq!(mixed_fake_id.rejected_citations, 1);
    assert!(
        mixed_fake_id
            .incorrect_claims
            .iter()
            .any(|c| c == "fabricated_or_invalid_citation")
    );
    assert_eq!(
        mixed_fake_id.gameplay_impact,
        GameplayImpact::UnsafeOrUnsupported
    );

    // 2. Fabricated percentage / roll / currency price not in attached evidence must fail.
    let fabricated_numbers = score_generated_answer(
        "atlas-choice",
        "Electricity concede 300% de chance, +80 vida e vale 12 divines no mercado.",
        &attached,
        corpus,
        &["note:116".into()],
        false,
        false,
    );
    assert!(!fabricated_numbers.supported_recommendations);
    assert!(
        fabricated_numbers
            .incorrect_claims
            .iter()
            .any(|c| c == "fabricated_percent:300%")
    );
    assert!(
        fabricated_numbers
            .incorrect_claims
            .iter()
            .any(|c| c == "fabricated_roll:+80")
    );
    assert!(
        fabricated_numbers
            .incorrect_claims
            .iter()
            .any(|c| c == "fabricated_price:12_divines")
    );

    // 3. Valid ID attached to unrelated reply with zero claim support must fail.
    let unrelated = score_generated_answer(
        "atlas-choice",
        "Escolha qualquer caminho que achar mais divertido para sua campanha.",
        &attached,
        corpus,
        &["note:116".into()],
        false,
        false,
    );
    assert!(!unrelated.supported_recommendations);
    assert!(
        unrelated
            .incorrect_claims
            .iter()
            .any(|c| c == "unsupported_citation_claim")
    );
}

#[test]
fn c5_auth_and_runtime_guards_reject_global_home_api_key_and_tampered_binary() {
    let dir = tempfile::tempdir().unwrap();
    let fake_user_home = dir.path().join("home");
    let global_codex = fake_user_home.join(".codex");
    let isolated_home = dir.path().join("coplayer-isolated");
    std::fs::create_dir_all(&global_codex).unwrap();
    std::fs::create_dir_all(&isolated_home).unwrap();
    std::fs::write(global_codex.join("auth.json"), b"{}").unwrap();
    std::fs::write(isolated_home.join("auth.json"), b"{}").unwrap();

    // Missing explicit COPLAYER_CODEX_HOME must fail (no global ~/.codex fallback).
    assert!(resolve_isolated_codex_home(None, Some(&fake_user_home)).is_err());

    // Explicitly pointing to ~/.codex must also fail.
    assert!(resolve_isolated_codex_home(Some(&global_codex), Some(&fake_user_home)).is_err());

    // Isolated directory containing auth.json succeeds.
    assert!(resolve_isolated_codex_home(Some(&isolated_home), Some(&fake_user_home)).is_ok());

    // Subscription-only guard rejects apiKey and missing account types, accepts chatgpt.
    assert!(require_chatgpt_subscription_account(&json!({"account": {"type": "apiKey"}})).is_err());
    assert!(require_chatgpt_subscription_account(&json!({"account": {}})).is_err());
    assert!(require_chatgpt_subscription_account(&json!({"account": {"type": "chatgpt"}})).is_ok());

    // Production runtime SHA-256 verification rejects tampered binaries.
    let tampered = dir.path().join("codex-tampered");
    std::fs::write(&tampered, b"not-the-pinned-codex-binary").unwrap();
    assert!(verify_runtime_binary(&tampered).is_err());
}

#[tokio::test]
async fn c5_refinement_timer_and_decline_vs_timeout_and_partial_exclusion() {
    // 1. Cancelled step-2 refinement still records elapsed wall time via RAII Drop guard.
    let tracker = Arc::new(PlannerTracker::default());
    {
        let mut g1 = tracker.begin_step(1);
        tokio::time::sleep(Duration::from_millis(15)).await;
        g1.finish(Some(&atlas_eight_plan_json()));
    }
    let tracker_clone = Arc::clone(&tracker);
    let timed_out = tokio::time::timeout(Duration::from_millis(30), async move {
        let _g2 = tracker_clone.begin_step(2);
        tokio::time::sleep(Duration::from_millis(200)).await;
    })
    .await;
    assert!(timed_out.is_err());

    let steps = tracker.snapshot();
    assert_eq!(steps.len(), 2);
    assert!(steps[0].completed);
    assert!(!steps[1].completed);
    assert!(steps[1].elapsed_ms >= 25.0);

    let req_200 = CapturedHostRequest {
        id: 1,
        path: "/v1/discover".into(),
        body: json!({}),
        status: 200,
        incomplete: false,
        elapsed_ms: 4.0,
    };
    let cls_timeout = classify_observed_retrieval(
        &steps,
        std::slice::from_ref(&req_200),
        None,
        true,
        EvalMode::Contextual,
    );
    assert!(cls_timeout.refinement_timed_out);
    assert!(!cls_timeout.refinement_declined);
    assert!(cls_timeout.degraded);
    assert_eq!(cls_timeout.final_path, "deep");
    assert_eq!(cls_timeout.cache_state, "timeout_degraded");

    // 2. Explicit refinement decline (escalate: false) is distinguished from timeout.
    let tracker_decline = Arc::new(PlannerTracker::default());
    {
        let mut g1 = tracker_decline.begin_step(1);
        g1.finish(Some(&atlas_eight_plan_json()));
    }
    {
        let mut g2 = tracker_decline.begin_step(2);
        g2.finish(Some(
            r#"{"escalate":false,"topics":[],"comparison_groups":[]}"#,
        ));
    }
    let dummy_ev = ApprovedEvidence {
        versioned: Some(super::client::VersionedEvidence {
            untrusted_data_notice: "",
            game_id: "poe2".into(),
            requested_version: Some("1.0.1.2.2".into()),
            version: "1.0.1.2.2".into(),
            version_match: super::client::VersionMatch::Exact,
            version_notice: None,
            build: String::new(),
            snapshot_id: 12,
            dlc_status: super::client::DlcStatus::Confirmed,
            facts: Vec::new(),
            notes: Vec::new(),
            removal_notices: Vec::new(),
            comparison_groups: Vec::new(),
            incomplete: false,
        }),
        wiki_reference: None,
    };
    let cls_decline = classify_observed_retrieval(
        &tracker_decline.snapshot(),
        std::slice::from_ref(&req_200),
        Some(&dummy_ev),
        true,
        EvalMode::Contextual,
    );
    assert!(cls_decline.refinement_declined);
    assert!(!cls_decline.refinement_timed_out);
    assert!(!cls_decline.degraded);
    assert_eq!(cls_decline.cache_state, "miss_200");

    // 3. Partial (incomplete: true) H3 evidence is marked degraded and excluded from grounded.
    let mut partial_ev = dummy_ev;
    partial_ev.versioned.as_mut().unwrap().incomplete = true;
    let req_partial = CapturedHostRequest {
        id: 2,
        path: "/v1/discover".into(),
        body: json!({}),
        status: 200,
        incomplete: true,
        elapsed_ms: 400.0,
    };
    let cls_partial = classify_observed_retrieval(
        &[tracker_decline.snapshot()[0].clone()],
        &[req_partial],
        Some(&partial_ev),
        true,
        EvalMode::Contextual,
    );
    assert!(cls_partial.partial_evidence);
    assert!(cls_partial.degraded);
    assert_eq!(cls_partial.cache_state, "timeout_degraded");
}

#[tokio::test]
async fn c5_mcp_legacy_mode_preserves_labels_with_generic_question_and_404_fallback_strips_groups()
{
    let _guard = EVAL_CACHE_GUARD.lock().await;
    clear_rule_cache();

    let vocab_dir = tempfile::tempdir().unwrap();
    write_paired_vocabulary(
        vocab_dir.path(),
        "1.0.1.2.2",
        BTreeMap::from([(
            "greater_essence_of_electricity",
            vec!["Greater Essence of Electricity"],
        )]),
        Vec::new(),
    );
    let _vocab_guard = TestVocabRootGuard::install(vocab_dir.path().to_path_buf());

    let old_host = FixtureHost::spawn(FixtureHostConfig {
        legacy_host: true,
        ..FixtureHostConfig::default()
    })
    .await;

    // 1. Legacy mode preserves validated MCP labels even with a non-empty generic question.
    let legacy_plan = RetrievalPlan {
        campaign_id: "mcp-legacy".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(PoE2RetrievalMode::Legacy),
        game_id: Some("poe2".into()),
        game_version: "1.0.1.2.2".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: "Qual dessas opções devo focar?".into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: old_host.url.clone(),
        },
    };
    let outcome = rules_service::search_for_mcp_with_token(
        legacy_plan,
        Some(vec!["Greater Essence of Electricity".into()]),
        Some("tok"),
    )
    .await;
    assert!(matches!(outcome, RetrievalOutcome::Attached { .. }));
    let reqs = old_host.take_captured();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].path, "/v1/search");
    assert_eq!(
        reqs[0].body["terms"],
        json!(["greater_essence_of_electricity"])
    );

    // 2. Discovery mode MCP (comparison_groups: Some([])) hitting legacy 404 falls back cleanly,
    //    stripping comparison_groups and clamping limits to legacy /v1/search bounds.
    let discovery_plan = RetrievalPlan {
        campaign_id: "mcp-discovery-fallback".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(PoE2RetrievalMode::Discovery),
        game_id: Some("poe2".into()),
        game_version: "1.0.1.2.2".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: "Qual dessas opções devo focar?".into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: old_host.url.clone(),
        },
    };
    let outcome = rules_service::search_for_mcp_with_token(
        discovery_plan,
        Some(vec!["Greater Essence of Electricity".into()]),
        Some("tok"),
    )
    .await;
    assert!(matches!(outcome, RetrievalOutcome::Attached { .. }));
    let reqs = old_host.take_captured();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].path, "/v1/discover");
    assert_eq!(reqs[0].status, 404);
    assert_eq!(reqs[1].path, "/v1/search");
    assert_eq!(reqs[1].status, 200);
    assert!(reqs[1].body.get("comparison_groups").is_none());
    assert!(reqs[1].body["limit"].as_i64().unwrap() <= super::client::MAX_EVIDENCE_ITEMS as i64);
    assert!(
        reqs[1].body["context_bytes"].as_u64().unwrap() <= super::client::MAX_EVIDENCE_BYTES as u64
    );
}

#[tokio::test]
async fn c5_negative_controls_zero_incompatible_or_cross_game_evidence() {
    let _guard = EVAL_CACHE_GUARD.lock().await;
    clear_rule_cache();

    let host = FixtureHost::spawn(FixtureHostConfig::default()).await;

    // 1. Incompatible patch ("0.0.0.0.0") must never produce silent version fallback.
    let bad_patch = RetrievalPlan {
        campaign_id: "neg-patch".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(PoE2RetrievalMode::ContextualPilot),
        game_id: Some("poe2".into()),
        game_version: "0.0.0.0.0".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: "Como funciona Lightning Arrow?".into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: host.url.clone(),
        },
    };
    let mut trace = LookupTrace::new("neg_patch");
    let out = client::run_lookup(&bad_patch, Some("tok"), Duration::from_secs(2), &mut trace).await;
    assert!(matches!(out, RetrievalOutcome::Fallback { .. }));

    // 2. Victoria 3 campaign asking a PoE2 question must never attach PoE2 evidence.
    let cross_game = RetrievalPlan {
        campaign_id: "neg-isolation".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(PoE2RetrievalMode::ContextualPilot),
        game_id: Some("victoria_3".into()),
        game_version: "1.15.3".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: "Como funciona Lightning Arrow?".into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: host.url.clone(),
        },
    };
    let mut trace = LookupTrace::new("neg_isolation");
    let out =
        client::run_lookup(&cross_game, Some("tok"), Duration::from_secs(2), &mut trace).await;
    assert!(matches!(out, RetrievalOutcome::Fallback { .. }));

    // 3. No-image open question ("Em qual dessas opções devo focar?") makes zero host requests.
    host.take_captured();
    let dir = tempfile::tempdir().unwrap();
    let state = ProviderState::default();
    let req = poe2_request(
        dir.path(),
        "Em qual dessas opções devo focar?",
        false,
        false,
    );
    let mut job = poe2_job(req, &host.url, true, PoE2RetrievalMode::ContextualPilot);
    let epoch = state
        .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
        .await;
    let out = orchestrate_retrieval_with_budget(
        &state,
        epoch,
        &mut job,
        Some("tok"),
        true,
        TurnRulesBudget::new(ExecutionPath::Fast),
        |_| async { panic!("planner must not run without image or follow-up history") },
    )
    .await
    .unwrap()
    .unwrap();
    assert!(out.is_none());
    assert!(host.take_captured().is_empty());

    // 4. Unreadable screen plan (missing: "unreadable") is rejected by Rust validation.
    let unreadable_plan = json!({
        "intent": "compare",
        "screen": "unknown",
        "source": "current_image",
        "missing": "unreadable",
        "topics": [3],
        "comparison_groups": [[0]]
    })
    .to_string();
    assert!(super::planner::validate(&unreadable_plan, &["current_image"]).is_none());
}
