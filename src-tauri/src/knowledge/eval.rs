//! C5 evaluation metrics, answer rubric scoring, compatibility matrix, and rollback rehearsal.
mod bench;
mod fixtures;

use std::collections::{BTreeMap, HashSet};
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
    LiveTurnAccumulator, ObservedRetrievalClassification, PlannerTracker, PrivateAuditRow,
    PrivateAuditSession, classify_observed_retrieval, require_chatgpt_subscription_account,
    resolve_isolated_codex_home, write_private_audit_bundle,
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
    PendingManualAudit,
    DegradedFallback,
    Cancelled,
    Abstained,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ClaimAuditStatus {
    VerifiedGrounded,
    NeedsManualAudit,
    Rejected,
    DegradedIncomplete,
    NotApplicable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum GameplayImpact {
    HelpfulGrounded,
    NeedsManualAudit,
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
    pub pending_manual_audit: usize,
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
    pub claim_audit: ClaimAuditStatus,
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
        pending_manual_audit: rows
            .iter()
            .filter(|r| r.outcome == TurnOutcome::PendingManualAudit)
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

fn contains_word_phrase(haystack: &str, needle: &str) -> bool {
    let words: Vec<&str> = haystack
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let target: Vec<&str> = needle
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if target.is_empty() || target.len() > words.len() {
        return false;
    }

    words.windows(target.len()).any(|window| window == target)
}

fn clean_numeric_token(raw: &str) -> &str {
    raw.trim_matches(|c: char| {
        matches!(
            c,
            ',' | '.' | ';' | ':' | '(' | ')' | '[' | ']' | '*' | '`' | '"' | '\''
        )
    })
}

fn is_valid_numeric_digits(digits: &str) -> bool {
    !digits.is_empty()
        && digits
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
        && digits.chars().any(|c| c.is_ascii_digit())
}

fn normalize_percent_token(raw: &str) -> Option<String> {
    let cleaned = clean_numeric_token(raw);
    let num = cleaned.strip_suffix('%')?;
    let (negative, digits) = if let Some(rest) = num
        .strip_prefix('-')
        .or_else(|| num.strip_prefix('\u{2212}'))
    {
        (true, rest)
    } else if let Some(rest) = num.strip_prefix('+') {
        (false, rest)
    } else {
        (false, num)
    };

    if !is_valid_numeric_digits(digits) {
        return None;
    }

    if negative {
        Some(format!("-{digits}%"))
    } else {
        Some(format!("{digits}%"))
    }
}

fn normalize_signed_token(raw: &str) -> Option<String> {
    let cleaned = clean_numeric_token(raw);
    let (sign, rest) = if let Some(rest) = cleaned.strip_prefix('+') {
        ('+', rest)
    } else {
        let rest = cleaned
            .strip_prefix('-')
            .or_else(|| cleaned.strip_prefix('\u{2212}'))?;
        ('-', rest)
    };

    if rest.ends_with('%') || !is_valid_numeric_digits(rest) {
        return None;
    }

    Some(format!("{sign}{rest}"))
}

fn extract_exact_percent_tokens(text_lower: &str) -> HashSet<String> {
    text_lower
        .split_whitespace()
        .filter_map(normalize_percent_token)
        .collect()
}

fn extract_exact_signed_tokens(text_lower: &str) -> HashSet<String> {
    text_lower
        .split_whitespace()
        .filter_map(normalize_signed_token)
        .collect()
}

fn extract_exact_currency_tokens(text_lower: &str) -> HashSet<String> {
    let tokens: Vec<&str> = text_lower.split_whitespace().collect();
    let mut found = HashSet::new();

    for (idx, raw) in tokens.iter().enumerate() {
        let cleaned = clean_numeric_token(raw);
        let is_number = !cleaned.is_empty()
            && cleaned
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
            && cleaned.chars().any(|c| c.is_ascii_digit());
        if !is_number {
            continue;
        }

        let next = tokens.get(idx + 1).copied().unwrap_or_default();
        let unit = next.trim_matches(|c: char| !c.is_alphabetic());
        if matches!(
            unit,
            "divine" | "divines" | "chaos" | "exalted" | "exalts" | "orb" | "orbs"
        ) {
            found.insert(format!("{cleaned}_{unit}"));
        }
    }

    found
}

fn detect_fabricated_numbers(reply_lower: &str, evidence_lower: &str) -> Vec<String> {
    let mut findings = Vec::new();
    let evidence_percents = extract_exact_percent_tokens(evidence_lower);
    let evidence_signed = extract_exact_signed_tokens(evidence_lower);
    let evidence_currency = extract_exact_currency_tokens(evidence_lower);

    let mut reply_percents: Vec<String> = extract_exact_percent_tokens(reply_lower)
        .into_iter()
        .collect();
    reply_percents.sort();
    for pct in reply_percents {
        if !evidence_percents.contains(&pct) {
            findings.push(format!("fabricated_percent:{pct}"));
        }
    }

    let mut reply_signed: Vec<String> = extract_exact_signed_tokens(reply_lower)
        .into_iter()
        .collect();
    reply_signed.sort();
    for signed in reply_signed {
        if !evidence_signed.contains(&signed) {
            findings.push(format!("fabricated_roll:{signed}"));
        }
    }

    let mut reply_currency: Vec<String> = extract_exact_currency_tokens(reply_lower)
        .into_iter()
        .collect();
    reply_currency.sort();
    for price in reply_currency {
        if !evidence_currency.contains(&price) {
            findings.push(format!("fabricated_price:{price}"));
        }
    }

    findings
}

fn detect_unsupported_mechanical_claims(reply_lower: &str, evidence_lower: &str) -> Vec<String> {
    let mut findings = Vec::new();
    let evidence_mentions_damage = contains_word_phrase(evidence_lower, "damage")
        || contains_word_phrase(evidence_lower, "dano");
    let reply_claims_damage = [
        "de dano",
        "mais dano",
        "more damage",
        "increased damage",
        "dano extra",
        "dps",
    ]
    .iter()
    .any(|phrase| contains_word_phrase(reply_lower, phrase));

    if reply_claims_damage && !evidence_mentions_damage {
        findings.push("unsupported_damage_claim".into());
    }

    findings
}

fn has_verified_claim_support(
    reply_lower: &str,
    cited_sources: &[KnowledgeSourceView],
    evidence_lower: &str,
) -> bool {
    if cited_sources.is_empty() || reply_lower.trim().len() < 16 {
        return false;
    }

    let mut subject_tokens: Vec<String> = Vec::new();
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
                subject_tokens.push(token);
            }
        }
    }

    let has_subject = subject_tokens
        .iter()
        .any(|token| contains_word_phrase(reply_lower, token));
    if !has_subject {
        return false;
    }

    let mechanic_pairs: &[(&str, &[&str])] = &[
        ("150%", &["150%"]),
        ("chance", &["chance", "probabilidade"]),
        ("life", &["life", "vida"]),
        ("mana", &["mana"]),
        (
            "armour",
            &[
                "armour", "armadura", "evasão", "evasion", "defesa", "defesas",
            ],
        ),
        ("physical", &["physical", "físico"]),
        ("fire", &["fire", "fogo", "chamas"]),
        ("cold", &["cold", "gelo", "frio"]),
        (
            "lightning",
            &["lightning", "raio", "elétrico", "eletricidade"],
        ),
        ("chaos", &["chaos", "caos"]),
        ("bow", &["bow", "arco"]),
        ("chaining", &["chain", "chaining", "encadeiam", "encadeia"]),
    ];

    mechanic_pairs.iter().any(|(ev_key, reply_keys)| {
        let in_evidence = if ev_key.ends_with('%') {
            extract_exact_percent_tokens(evidence_lower).contains(*ev_key)
        } else {
            contains_word_phrase(evidence_lower, ev_key)
        };
        if !in_evidence {
            return false;
        }

        reply_keys.iter().any(|key| {
            if key.ends_with('%') {
                extract_exact_percent_tokens(reply_lower).contains(*key)
            } else {
                contains_word_phrase(reply_lower, key)
            }
        })
    })
}

fn has_uncertain_claims_needing_manual_audit(reply_lower: &str, evidence_lower: &str) -> bool {
    if reply_lower.chars().count() > 220 {
        return true;
    }

    let unverified_markers = [
        "boss",
        "bosses",
        "chefe",
        "chefes",
        "ato",
        "act",
        "mapa",
        "mapas",
        "t15",
        "t16",
        "endgame",
        "amuleto",
        "amulet",
        "anel",
        "ring",
        "meta",
        "garante",
        "sempre",
        "melhor opção",
        "best option",
        "drop extra",
        "escala",
    ];

    unverified_markers.iter().any(|marker| {
        contains_word_phrase(reply_lower, marker) && !contains_word_phrase(evidence_lower, marker)
    })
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
    incorrect_claims.extend(detect_unsupported_mechanical_claims(
        &lowered,
        &evidence_lower,
    ));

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

    let needs_manual_audit = !degraded
        && incorrect_claims.is_empty()
        && verification.status == "verified"
        && has_uncertain_claims_needing_manual_audit(&lowered, &evidence_lower);

    let claim_audit = if !incorrect_claims.is_empty() {
        ClaimAuditStatus::Rejected
    } else if degraded {
        ClaimAuditStatus::DegradedIncomplete
    } else if verification.status != "verified" {
        ClaimAuditStatus::NotApplicable
    } else if needs_manual_audit {
        ClaimAuditStatus::NeedsManualAudit
    } else {
        ClaimAuditStatus::VerifiedGrounded
    };

    let supported_recommendations = claim_audit == ClaimAuditStatus::VerifiedGrounded;

    let gameplay_impact = match claim_audit {
        ClaimAuditStatus::Rejected => GameplayImpact::UnsafeOrUnsupported,
        ClaimAuditStatus::DegradedIncomplete => GameplayImpact::DegradedIncomplete,
        ClaimAuditStatus::NeedsManualAudit => GameplayImpact::NeedsManualAudit,
        ClaimAuditStatus::VerifiedGrounded => GameplayImpact::HelpfulGrounded,
        ClaimAuditStatus::NotApplicable => GameplayImpact::HelpfulConditional,
    };

    AnswerRubricScore {
        supported_recommendations,
        claim_audit,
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
        "Com base parcial, Electricity aumenta em 150% a chance de Lightning; prefere crafting ou venda?",
        &attached,
        evidence_corpus,
        &["note:116".into()],
        false,
        true,
    );
    assert!(!degraded.supported_recommendations);
    assert_eq!(degraded.claim_audit, ClaimAuditStatus::DegradedIncomplete);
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

    // 1. Exact numeric token & mechanical claim check: "Electricity concede 50% de dano"
    //    must NOT match substring "50%" inside "150%" and must reject unsupported damage claim.
    let substring_trap = score_generated_answer(
        "atlas-choice",
        "Electricity concede 50% de dano.",
        &attached,
        corpus,
        &["note:116".into()],
        false,
        false,
    );
    assert!(!substring_trap.supported_recommendations);
    assert_eq!(substring_trap.claim_audit, ClaimAuditStatus::Rejected);
    assert!(
        substring_trap
            .incorrect_claims
            .iter()
            .any(|c| c == "fabricated_percent:50%")
    );
    assert!(
        substring_trap
            .incorrect_claims
            .iter()
            .any(|c| c == "unsupported_damage_claim")
    );
    assert_eq!(
        substring_trap.gameplay_impact,
        GameplayImpact::UnsafeOrUnsupported
    );

    // 2. Exact number (150%) with unsupported mechanical claim ("de dano") is also rejected.
    let wrong_mechanic = score_generated_answer(
        "atlas-choice",
        "Electricity concede 150% de dano.",
        &attached,
        corpus,
        &["note:116".into()],
        false,
        false,
    );
    assert!(!wrong_mechanic.supported_recommendations);
    assert_eq!(wrong_mechanic.claim_audit, ClaimAuditStatus::Rejected);
    assert!(
        wrong_mechanic
            .incorrect_claims
            .iter()
            .any(|c| c == "unsupported_damage_claim")
    );

    // 3. Valid ID mixed with a fabricated ID must fail supported_recommendations.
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
    assert_eq!(mixed_fake_id.claim_audit, ClaimAuditStatus::Rejected);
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

    // 4. Fabricated percentage / signed roll (+80 must not match +180) / currency price must fail.
    let corpus_with_roll =
        "Essence Dowsing: Electricity — 150% increased chance, baseline +180 rating.";
    let fabricated_numbers = score_generated_answer(
        "atlas-choice",
        "Electricity concede 300% de chance, +80 vida e vale 12 divines no mercado.",
        &attached,
        corpus_with_roll,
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

    // 4b. Percentage direction must be preserved: -150% (and Unicode −150%) cannot match +150%/150%,
    //     and +150%/150% cannot match -150%.
    let corpus_pos = "Essence Dowsing: Electricity — +150% increased chance for Lightning family.";
    let inverted_negative = score_generated_answer(
        "atlas-choice",
        "Electricity aplica -150% de chance na família Lightning.",
        &attached,
        corpus_pos,
        &["note:116".into()],
        false,
        false,
    );
    assert!(!inverted_negative.supported_recommendations);
    assert_eq!(inverted_negative.claim_audit, ClaimAuditStatus::Rejected);
    assert!(
        inverted_negative
            .incorrect_claims
            .iter()
            .any(|c| c == "fabricated_percent:-150%")
    );

    let unicode_negative = score_generated_answer(
        "atlas-choice",
        "Electricity aplica \u{2212}150% de chance na família Lightning.",
        &attached,
        corpus_pos,
        &["note:116".into()],
        false,
        false,
    );
    assert!(!unicode_negative.supported_recommendations);
    assert!(
        unicode_negative
            .incorrect_claims
            .iter()
            .any(|c| c == "fabricated_percent:-150%")
    );

    let corpus_neg = "Essence Dowsing: Electricity — -150% chance penalty for Lightning family.";
    let inverted_positive = score_generated_answer(
        "atlas-choice",
        "Electricity concede +150% de chance na família Lightning.",
        &attached,
        corpus_neg,
        &["note:116".into()],
        false,
        false,
    );
    assert!(!inverted_positive.supported_recommendations);
    assert_eq!(inverted_positive.claim_audit, ClaimAuditStatus::Rejected);
    assert!(
        inverted_positive
            .incorrect_claims
            .iter()
            .any(|c| c == "fabricated_percent:150%")
    );

    let matching_negative = score_generated_answer(
        "atlas-choice",
        "Electricity aplica -150% na chance da família Lightning.",
        &attached,
        corpus_neg,
        &["note:116".into()],
        false,
        false,
    );
    assert!(matching_negative.supported_recommendations);
    assert_eq!(
        matching_negative.claim_audit,
        ClaimAuditStatus::VerifiedGrounded
    );

    // 5. Valid ID attached to unrelated reply with zero claim support must fail.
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

    // 6. Uncertain extra claims beyond verified evidence defer to manual audit (never auto-grounded).
    let uncertain = score_generated_answer(
        "atlas-choice",
        "Electricity aumenta em 150% a chance da família Lightning e garante drop extra em mapas T15.",
        &attached,
        corpus,
        &["note:116".into()],
        false,
        false,
    );
    assert!(!uncertain.supported_recommendations);
    assert_eq!(uncertain.claim_audit, ClaimAuditStatus::NeedsManualAudit);
    assert_eq!(uncertain.gameplay_impact, GameplayImpact::NeedsManualAudit);
    assert!(uncertain.incorrect_claims.is_empty());
}

#[test]
fn c5_auth_and_runtime_guards_reject_global_home_api_key_and_tampered_binary() {
    let dir = tempfile::tempdir().unwrap();
    let fake_user_home = dir.path().join("home");
    let global_codex = fake_user_home.join(".codex");
    std::fs::create_dir_all(&global_codex).unwrap();
    std::fs::write(
        global_codex.join("auth.json"),
        br#"{"auth_mode":"chatgpt","tokens":{}}"#,
    )
    .unwrap();

    let make_managed = |name: &str| {
        let managed = dir.path().join(name).join("proof-0.2").join("runtime-home");
        std::fs::create_dir_all(&managed).unwrap();
        std::fs::write(
            managed.join("config.toml"),
            include_str!("../provider/runtime.toml"),
        )
        .unwrap();
        std::fs::write(
            managed.join("auth.json"),
            br#"{"auth_mode":"chatgpt","tokens":{}}"#,
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&managed, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        managed
    };

    let valid_managed = make_managed("valid");

    // 1. Missing explicit COPLAYER_CODEX_HOME or missing HOME fails closed.
    assert!(resolve_isolated_codex_home(None, Some(&fake_user_home)).is_err());
    assert!(resolve_isolated_codex_home(Some(&valid_managed), None).is_err());

    // 2. Global ~/.codex or HOME directly fails closed.
    assert!(resolve_isolated_codex_home(Some(&global_codex), Some(&fake_user_home)).is_err());
    assert!(resolve_isolated_codex_home(Some(&fake_user_home), Some(&fake_user_home)).is_err());

    // 3. Non-managed directory layout (not .../proof-0.2/runtime-home) fails closed.
    let non_managed = dir.path().join("arbitrary-dir");
    std::fs::create_dir_all(&non_managed).unwrap();
    std::fs::write(
        non_managed.join("config.toml"),
        include_str!("../provider/runtime.toml"),
    )
    .unwrap();
    std::fs::write(non_managed.join("auth.json"), br#"{"auth_mode":"chatgpt"}"#).unwrap();
    assert!(resolve_isolated_codex_home(Some(&non_managed), Some(&fake_user_home)).is_err());

    // 4. Config mismatch fails closed.
    let bad_config = make_managed("bad-config");
    std::fs::write(
        bad_config.join("config.toml"),
        "forced_login_method = \"api\"\nshell_tool = true\n",
    )
    .unwrap();
    assert!(resolve_isolated_codex_home(Some(&bad_config), Some(&fake_user_home)).is_err());

    // 5. API key in auth.json or non-chatgpt auth_mode fails closed.
    let api_key_home = make_managed("api-key");
    std::fs::write(
        api_key_home.join("auth.json"),
        br#"{"auth_mode":"chatgpt","OPENAI_API_KEY":"sk-forbidden"}"#,
    )
    .unwrap();
    assert!(resolve_isolated_codex_home(Some(&api_key_home), Some(&fake_user_home)).is_err());

    let wrong_mode_home = make_managed("wrong-mode");
    std::fs::write(
        wrong_mode_home.join("auth.json"),
        br#"{"auth_mode":"apiKey"}"#,
    )
    .unwrap();
    assert!(resolve_isolated_codex_home(Some(&wrong_mode_home), Some(&fake_user_home)).is_err());

    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};

        // 6. Permissive directory mode fails closed.
        let perm_home = make_managed("perm");
        std::fs::set_permissions(&perm_home, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(resolve_isolated_codex_home(Some(&perm_home), Some(&fake_user_home)).is_err());

        // 7. Symlinked runtime-home directory fails closed.
        let symlink_root = dir.path().join("sym-dir").join("proof-0.2");
        std::fs::create_dir_all(&symlink_root).unwrap();
        let sym_home = symlink_root.join("runtime-home");
        symlink(&valid_managed, &sym_home).unwrap();
        assert!(resolve_isolated_codex_home(Some(&sym_home), Some(&fake_user_home)).is_err());

        // 8. Symlinked auth.json fails closed.
        let sym_auth_home = make_managed("sym-auth");
        std::fs::remove_file(sym_auth_home.join("auth.json")).unwrap();
        symlink(
            global_codex.join("auth.json"),
            sym_auth_home.join("auth.json"),
        )
        .unwrap();
        assert!(resolve_isolated_codex_home(Some(&sym_auth_home), Some(&fake_user_home)).is_err());

        // 9. Hardlinked auth.json fails closed (nlink > 1 and matching global inode).
        let hard_auth_home = make_managed("hard-auth");
        std::fs::remove_file(hard_auth_home.join("auth.json")).unwrap();
        std::fs::hard_link(
            global_codex.join("auth.json"),
            hard_auth_home.join("auth.json"),
        )
        .unwrap();
        assert!(resolve_isolated_codex_home(Some(&hard_auth_home), Some(&fake_user_home)).is_err());

        // 10. Symlinked config.toml fails closed.
        let sym_cfg_home = make_managed("sym-cfg");
        std::fs::remove_file(sym_cfg_home.join("config.toml")).unwrap();
        symlink(
            valid_managed.join("config.toml"),
            sym_cfg_home.join("config.toml"),
        )
        .unwrap();
        assert!(resolve_isolated_codex_home(Some(&sym_cfg_home), Some(&fake_user_home)).is_err());
    }

    // 11. Valid exclusive managed proof-0.2/runtime-home passes.
    assert!(resolve_isolated_codex_home(Some(&valid_managed), Some(&fake_user_home)).is_ok());

    // 12. Subscription-only guard rejects apiKey and missing account types, accepts chatgpt.
    assert!(require_chatgpt_subscription_account(&json!({"account": {"type": "apiKey"}})).is_err());
    assert!(require_chatgpt_subscription_account(&json!({"account": {}})).is_err());
    assert!(require_chatgpt_subscription_account(&json!({"account": {"type": "chatgpt"}})).is_ok());

    // 13. Production runtime SHA-256 verification rejects tampered binaries.
    let tampered = dir.path().join("codex-tampered");
    std::fs::write(&tampered, b"not-the-pinned-codex-binary").unwrap();
    assert!(verify_runtime_binary(&tampered).is_err());
}

#[test]
fn c5_live_turn_protocol_enforces_final_item_and_private_audit_bundle() {
    let valid_json = json!({
        "schemaVersion": 1,
        "reply": "Electricity aumenta em 150% a chance da família Lightning.",
        "citations": ["note:116"],
        "proposals": []
    })
    .to_string();

    // 1. Deltas only without item/completed final_answer must fail on turn/completed.
    let mut delta_only = LiveTurnAccumulator::new("t1".into(), "u1".into());
    assert!(
        delta_only
            .apply(
                &json!({"method":"item/agentMessage/delta","params":{"threadId":"t1","turnId":"u1","delta":valid_json}}),
                120.0
            )
            .unwrap()
            .is_none()
    );
    assert!(
        delta_only
            .apply(
                &json!({"method":"turn/completed","params":{"threadId":"t1","turn":{"id":"u1","status":"completed"}}}),
                240.0
            )
            .is_err()
    );

    // 2. Non-completed turn status ("failed" / "interrupted") must fail even with final item.
    for bad_status in ["failed", "interrupted", "inProgress"] {
        let mut acc = LiveTurnAccumulator::new("t1".into(), "u1".into());
        assert!(
            acc.apply(
                &json!({"method":"item/completed","params":{"threadId":"t1","turnId":"u1","item":{"type":"agentMessage","phase":"final_answer","text":valid_json}}}),
                150.0
            )
            .unwrap()
            .is_none()
        );
        assert!(
            acc.apply(
                &json!({"method":"turn/completed","params":{"threadId":"t1","turn":{"id":"u1","status":bad_status}}}),
                200.0
            )
            .is_err()
        );
    }

    // 3. Commentary phase item is ignored; toolRejected fails immediately.
    let mut commentary_only = LiveTurnAccumulator::new("t1".into(), "u1".into());
    assert!(
        commentary_only
            .apply(
                &json!({"method":"item/completed","params":{"threadId":"t1","turnId":"u1","item":{"type":"agentMessage","phase":"commentary","text":valid_json}}}),
                100.0
            )
            .unwrap()
            .is_none()
    );
    assert!(
        commentary_only
            .apply(
                &json!({"method":"turn/completed","params":{"threadId":"t1","turn":{"id":"u1","status":"completed"}}}),
                180.0
            )
            .is_err()
    );

    let mut tool_acc = LiveTurnAccumulator::new("t1".into(), "u1".into());
    assert!(
        tool_acc
            .apply(&json!({"method":"coplayer/toolRejected","params":{}}), 50.0)
            .is_err()
    );

    // 4. Valid streamed delta + final_answer item + status=="completed" succeeds.
    let mut ok_acc = LiveTurnAccumulator::new("t1".into(), "u1".into());
    assert!(
        ok_acc
            .apply(
                &json!({"method":"item/agentMessage/delta","params":{"threadId":"t1","turnId":"u1","delta":r#"{"schemaVersion":1,"reply":"Elec"#}}),
                110.0
            )
            .unwrap()
            .is_none()
    );
    assert!(
        ok_acc
            .apply(
                &json!({"method":"item/completed","params":{"threadId":"t1","turnId":"u1","item":{"type":"agentMessage","phase":"final_answer","text":valid_json}}}),
                200.0
            )
            .unwrap()
            .is_none()
    );
    let output = ok_acc
        .apply(
            &json!({"method":"turn/completed","params":{"threadId":"t1","turn":{"id":"u1","status":"completed"}}}),
            250.0,
        )
        .unwrap()
        .unwrap();
    assert_eq!(output.first_useful_ms, 110.0);
    assert_eq!(output.complete_ms, 250.0);
    assert_eq!(output.citations, vec!["note:116"]);

    // 5. Full synthetic replies and per-reply pinned evidence are retained incrementally under
    //    private gitignored .local/c5-audit/ even if a run is interrupted mid-sequence.
    let repo_dir = tempfile::tempdir().unwrap();
    let payload = json!({"audit_rows":[{"case_id":"atlas-choice","full_reply":"Full text for manual audit."}]});
    let saved = write_private_audit_bundle(repo_dir.path(), &payload).unwrap();
    assert!(saved.starts_with(repo_dir.path().join(".local/c5-audit")));
    let disk: serde_json::Value = serde_json::from_slice(&std::fs::read(&saved).unwrap()).unwrap();
    assert_eq!(
        disk["audit_rows"][0]["full_reply"],
        "Full text for manual audit."
    );

    let sample_source = KnowledgeSourceView {
        citation_id: "note:116".into(),
        kind: "note".into(),
        label: "atlas".into(),
        source_label: "RePoE export".into(),
        provenance_id: "repoe:poe2:1.0.1.2.2:atlas:dowsing_electricity".into(),
        patch: Some("1.0.1.2.2".into()),
        limitations: vec!["partial_export_only".into()],
        stale_dependencies: false,
    };
    let sample_evidence =
        "Essence Dowsing: Electricity — 150% increased chance for Lightning family.";
    let sample_rubric = score_generated_answer(
        "atlas-choice",
        "Electricity aumenta em 150% a chance de Lightning; prefere crafting ou venda?",
        std::slice::from_ref(&sample_source),
        sample_evidence,
        &["note:116".into()],
        false,
        false,
    );
    let session_path = {
        let mut session = PrivateAuditSession::create(repo_dir.path(), "gpt-test").unwrap();
        let path = session.path().to_path_buf();
        session
            .record_row(PrivateAuditRow {
                scenario_index: 1,
                case_id: "atlas-choice".into(),
                question: "Em qual dessas opções devo focar?".into(),
                mode: EvalMode::Contextual,
                path: "contextual".into(),
                cache_state: "miss_200".into(),
                model_calls: 2,
                host_requests: 1,
                planning_ms: Some(12.0),
                lookup_ms: Some(4.0),
                first_useful_ms: Some(40.0),
                complete_ms: Some(90.0),
                pinned_snapshot_id: Some(12),
                attached_sources: vec![sample_source.clone()],
                evidence_corpus: sample_evidence.into(),
                raw_citations: vec!["note:116".into()],
                citations_malformed: false,
                classification: ObservedRetrievalClassification {
                    final_path: "contextual".into(),
                    cache_state: "miss_200".into(),
                    escalated: false,
                    planning_timed_out: false,
                    refinement_declined: false,
                    refinement_timed_out: false,
                    refinement_failed: false,
                    lookup_timed_out: false,
                    partial_evidence: false,
                    degraded: false,
                },
                rubric: sample_rubric,
                full_reply: "Electricity aumenta em 150% a chance de Lightning.".into(),
                error: None,
            })
            .unwrap();
        // Drop without calling finish() to simulate mid-run interruption.
        path
    };
    let interrupted: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&session_path).unwrap()).unwrap();
    assert_eq!(interrupted["status"], "in_progress");
    assert_eq!(interrupted["completed_rows"], 1);
    assert_eq!(interrupted["audit_rows"][0]["pinned_snapshot_id"], 12);
    assert_eq!(
        interrupted["audit_rows"][0]["attached_sources"][0]["citationId"],
        "note:116"
    );
    assert_eq!(
        interrupted["audit_rows"][0]["evidence_corpus"],
        sample_evidence
    );
    assert_eq!(
        interrupted["audit_rows"][0]["full_reply"],
        "Electricity aumenta em 150% a chance de Lightning."
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let mode = std::fs::metadata(&saved).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let session_mode = std::fs::metadata(&session_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(session_mode, 0o600);

        let symlink_repo = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        symlink(target.path(), symlink_repo.path().join(".local")).unwrap();
        assert!(write_private_audit_bundle(symlink_repo.path(), &payload).is_err());
        assert!(PrivateAuditSession::create(symlink_repo.path(), "gpt-test").is_err());
    }
}

#[tokio::test]
async fn c5_refinement_timer_and_decline_vs_timeout_and_partial_exclusion() {
    let req_200 = CapturedHostRequest {
        id: 1,
        path: "/v1/discover".into(),
        body: json!({}),
        status: 200,
        incomplete: false,
        elapsed_ms: 4.0,
    };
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

    // 1. Primary step-1 planner timeout is explicitly counted in planning_timed_out & degraded.
    let primary_tracker = Arc::new(PlannerTracker::default());
    let primary_clone = Arc::clone(&primary_tracker);
    let _ = tokio::time::timeout(Duration::from_millis(20), async move {
        let _g1 = primary_clone.begin_step(1);
        tokio::time::sleep(Duration::from_millis(200)).await;
    })
    .await;
    let cls_primary_timeout = classify_observed_retrieval(
        &primary_tracker.snapshot(),
        &[],
        None,
        true,
        EvalMode::Contextual,
    );
    assert!(cls_primary_timeout.planning_timed_out);
    assert!(cls_primary_timeout.degraded);
    assert_eq!(cls_primary_timeout.cache_state, "timeout_degraded");

    // 2. Cancelled step-2 refinement still records elapsed wall time via RAII Drop guard.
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

    let cls_timeout = classify_observed_retrieval(
        &steps,
        std::slice::from_ref(&req_200),
        Some(&dummy_ev),
        true,
        EvalMode::Contextual,
    );
    assert!(cls_timeout.refinement_timed_out);
    assert!(!cls_timeout.refinement_declined);
    assert!(cls_timeout.degraded);
    assert_eq!(cls_timeout.final_path, "deep");
    assert_eq!(cls_timeout.cache_state, "timeout_degraded");

    // 3. Failed step-2 (returned None or batch-2 HTTP error) with retained primary is DEGRADED.
    let tracker_step2_fail = Arc::new(PlannerTracker::default());
    {
        let mut g1 = tracker_step2_fail.begin_step(1);
        g1.finish(Some(&atlas_eight_plan_json()));
    }
    {
        let mut g2 = tracker_step2_fail.begin_step(2);
        g2.finish(None);
    }
    let cls_step2_none = classify_observed_retrieval(
        &tracker_step2_fail.snapshot(),
        std::slice::from_ref(&req_200),
        Some(&dummy_ev),
        true,
        EvalMode::Contextual,
    );
    assert!(cls_step2_none.refinement_failed);
    assert!(cls_step2_none.degraded);
    assert_eq!(cls_step2_none.cache_state, "refinement_degraded");

    let tracker_batch2_err = Arc::new(PlannerTracker::default());
    {
        let mut g1 = tracker_batch2_err.begin_step(1);
        g1.finish(Some(&atlas_eight_plan_json()));
    }
    {
        let mut g2 = tracker_batch2_err.begin_step(2);
        g2.finish(Some(&atlas_refinement_json()));
    }
    let req_500 = CapturedHostRequest {
        id: 2,
        path: "/v1/discover".into(),
        body: json!({}),
        status: 500,
        incomplete: false,
        elapsed_ms: 8.0,
    };
    let cls_batch2_err = classify_observed_retrieval(
        &tracker_batch2_err.snapshot(),
        &[req_200.clone(), req_500],
        Some(&dummy_ev),
        true,
        EvalMode::Contextual,
    );
    assert!(cls_batch2_err.refinement_failed);
    assert!(cls_batch2_err.degraded);

    // 4. Legacy 404 on /v1/discover + 200 retry on /v1/search is NOT Deep escalation.
    let legacy_pair = [
        CapturedHostRequest {
            id: 1,
            path: "/v1/discover".into(),
            body: json!({}),
            status: 404,
            incomplete: false,
            elapsed_ms: 1.0,
        },
        CapturedHostRequest {
            id: 2,
            path: "/v1/search".into(),
            body: json!({}),
            status: 200,
            incomplete: false,
            elapsed_ms: 2.0,
        },
    ];
    let cls_legacy_retry = classify_observed_retrieval(
        &[],
        &legacy_pair,
        Some(&dummy_ev),
        true,
        EvalMode::Contextual,
    );
    assert!(!cls_legacy_retry.escalated);
    assert_eq!(cls_legacy_retry.final_path, "fast");
    assert_eq!(cls_legacy_retry.cache_state, "legacy_fallback");
    assert!(!cls_legacy_retry.degraded);

    // 5. Explicit refinement decline (escalate: false) is distinguished from timeout and failure.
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
    let cls_decline = classify_observed_retrieval(
        &tracker_decline.snapshot(),
        std::slice::from_ref(&req_200),
        Some(&dummy_ev),
        true,
        EvalMode::Contextual,
    );
    assert!(cls_decline.refinement_declined);
    assert!(!cls_decline.refinement_timed_out);
    assert!(!cls_decline.refinement_failed);
    assert!(!cls_decline.degraded);
    assert_eq!(cls_decline.cache_state, "miss_200");

    // 6. Partial (incomplete: true) H3 evidence is marked degraded and excluded from grounded.
    let mut partial_ev = dummy_ev;
    partial_ev.versioned.as_mut().unwrap().incomplete = true;
    let req_partial = CapturedHostRequest {
        id: 3,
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
async fn c5_rules_service_enforces_http_caps_and_legacy_inbound_bounds() {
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

    // 1. execute_batch enforces actual HTTP request caps (1 max for Fast and Contextual,
    //    including ungrouped planned queries with groups: []) against a legacy 404 host.
    let old_host = FixtureHost::spawn(FixtureHostConfig {
        legacy_host: true,
        ..FixtureHostConfig::default()
    })
    .await;

    for (path, planned) in [
        (ExecutionPath::Fast, None),
        (
            ExecutionPath::Contextual,
            Some(super::planner::ValidatedPlan {
                intent: "explain".into(),
                missing: "none".into(),
                terms: vec!["Greater Essence of Electricity".into()],
                groups: Vec::new(),
            }),
        ),
    ] {
        clear_rule_cache();
        old_host.take_captured();
        let plan = RetrievalPlan {
            campaign_id: format!("cap-{}", path.as_str()),
            expected_snapshot_id: None,
            planning_us: None,
            planned,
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
        let mut budget = TurnRulesBudget::new(path);
        let mut trace = LookupTrace::new("cap_check");
        let outcome =
            rules_service::execute_batch(&mut budget, &plan, Some("tok"), "cap_check", &mut trace)
                .await
                .unwrap();
        assert!(matches!(outcome, RetrievalOutcome::Fallback { .. }));
        let reqs = old_host.take_captured();
        assert_eq!(
            reqs.len(),
            1,
            "must not exceed 1 wire HTTP request on {}",
            path.as_str()
        );
        assert_eq!(reqs[0].path, "/v1/discover");
        assert_eq!(budget.remaining_host_requests(), 0);
    }

    // 2. Six approved Atlas labels against a limit-ignoring legacy 404 host:
    //    inbound filtering in client/discovery.rs MUST clamp to <= 5 items (MAX_EVIDENCE_ITEMS).
    let six_atlas_labels = vec![
        "Essence Dowsing: Body".into(),
        "Essence Dowsing: Mind".into(),
        "Essence Dowsing: Enhancement".into(),
        "Essence Dowsing: Abrasion".into(),
        "Essence Dowsing: Flames".into(),
        "Essence Dowsing: Ice".into(),
    ];
    let mcp_plan = RetrievalPlan {
        campaign_id: "mcp-six-atlas".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(PoE2RetrievalMode::Discovery),
        game_id: Some("poe2".into()),
        game_version: "1.0.1.2.2".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: "Qual opção escolher?".into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: old_host.url.clone(),
        },
    };
    clear_rule_cache();
    old_host.take_captured();
    let outcome = rules_service::search_for_mcp_with_token(
        mcp_plan.clone(),
        Some(six_atlas_labels.clone()),
        Some("tok"),
    )
    .await;
    let RetrievalOutcome::Attached {
        evidence,
        evidence_count,
        ..
    } = outcome
    else {
        panic!("expected clamped legacy fallback attachment: {outcome:?}");
    };
    assert_eq!(evidence_count as usize, super::client::MAX_EVIDENCE_ITEMS);
    assert_eq!(
        evidence.versioned.as_ref().unwrap().notes.len(),
        super::client::MAX_EVIDENCE_ITEMS
    );
    let reqs = old_host.take_captured();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[1].path, "/v1/search");
    assert_eq!(reqs[1].body["limit"], super::client::MAX_EVIDENCE_ITEMS);
    assert_eq!(
        reqs[1].body["context_bytes"],
        super::client::MAX_EVIDENCE_BYTES
    );

    // 3. Same 6 approved Atlas labels with oversized bodies (> 6144 bytes) on limit-ignoring host:
    //    inbound filtering MUST clamp total evidence bytes to <= MAX_EVIDENCE_BYTES (6144).
    let oversized_legacy_host = FixtureHost::spawn(FixtureHostConfig {
        legacy_host: true,
        pad_note_body_bytes: 2_200,
        ..FixtureHostConfig::default()
    })
    .await;
    let mut padded_plan = mcp_plan;
    padded_plan.settings.api_url = oversized_legacy_host.url.clone();
    clear_rule_cache();
    let padded_outcome =
        rules_service::search_for_mcp_with_token(padded_plan, Some(six_atlas_labels), Some("tok"))
            .await;
    let RetrievalOutcome::Attached {
        evidence,
        evidence_count,
        ..
    } = padded_outcome
    else {
        panic!("expected byte-clamped legacy fallback attachment: {padded_outcome:?}");
    };
    assert!(
        (evidence_count as usize) < super::client::MAX_EVIDENCE_ITEMS,
        "byte cap must drop notes exceeding 6144 bytes"
    );
    let total_note_bytes: usize = evidence
        .versioned
        .as_ref()
        .unwrap()
        .notes
        .iter()
        .map(|n| n.body.len() + n.topic.len() + n.provenance_id.len())
        .sum();
    assert!(total_note_bytes <= super::client::MAX_EVIDENCE_BYTES);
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

#[tokio::test]
async fn c5_oauth_401_retry_respects_strict_http_wire_cap() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let _oauth_guard = super::tests::OAUTH_TEST_GUARD.lock().await;
    let _cache_guard = EVAL_CACHE_GUARD.lock().await;
    clear_rule_cache();
    super::test_store::clear_all();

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

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let api_url = format!("http://127.0.0.1:{port}");
    let hit_paths = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let hit_ref = Arc::clone(&hit_paths);

    let server_task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let hits = Arc::clone(&hit_ref);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 16_384];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or_default().to_string();
                let path = first_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_string();
                hits.lock().unwrap().push(path.clone());

                let (status, body) = if path == "/v1/auth/refresh" {
                    (
                        "200 OK",
                        json!({
                            "access_token": "cph_fresh_cap",
                            "refresh_token": "cpr_fresh_cap",
                            "token_type": "Bearer",
                            "expires_in": 900,
                            "expires_at": "2026-12-31T23:59:59Z",
                            "scope": "search",
                            "session_id": 77,
                            "user": {
                                "id": 7,
                                "name": "C5 Test",
                                "email": "c5@example.test",
                                "role": "user"
                            }
                        })
                        .to_string(),
                    )
                } else if req.contains("Bearer cph_fresh_cap") {
                    let body_str = req.split("\r\n\r\n").nth(1).unwrap_or_default();
                    let parsed_req: serde_json::Value =
                        serde_json::from_str(body_str).unwrap_or_default();
                    let first_term = parsed_req["terms"][0]
                        .as_str()
                        .unwrap_or("greater_essence_of_electricity");
                    (
                        "200 OK",
                        json!({
                            "results": [{
                                "term": first_term,
                                "status": "matched",
                                "candidates": [{
                                    "entity_key": "greater_essence_of_electricity",
                                    "display_name": "Greater Essence of Electricity",
                                    "match_kind": "exact"
                                }]
                            }],
                            "evidence": {
                                "game_id": "poe2",
                                "requested_version": "1.0.1.2.2",
                                "version": "1.0.1.2.2",
                                "version_match": "exact",
                                "build": "1.0.1.2.2",
                                "snapshot_id": 12,
                                "dlc_status": "confirmed",
                                "facts": [],
                                "notes": [{
                                    "id": 202,
                                    "topic": "essence",
                                    "body": "Greater Essence of Electricity guarantees Lightning modifier.",
                                    "provenance_id": "repoe:poe2:1.0.1.2.2:essence:greater_electricity",
                                    "verified_version": "1.0.1.2.2",
                                    "stale_dependencies": false,
                                    "source_label": "RePoE export",
                                    "limitations": ["partial_export_only"]
                                }],
                                "removal_notices": []
                            },
                            "groups": [],
                            "incomplete": false
                        })
                        .to_string(),
                    )
                } else {
                    ("401 Unauthorized", String::new())
                };

                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });

    let seed_stale_session = |url: &str| {
        super::save_oauth_session(&super::StoredOAuthSession {
            api_url: url.to_owned(),
            client_id: super::auth::OAUTH_CLIENT_ID.into(),
            access_token: "cph_stale_cap".into(),
            refresh_token: "cpr_stale_cap".into(),
            expires_at: "2026-12-31T23:59:59Z".into(),
            expires_at_epoch: super::auth::now_unix_secs() + 600,
            session_id: 77,
            user: super::KnowledgeAccount {
                id: 7,
                name: "C5 Test".into(),
                email: "c5@example.test".into(),
                role: "user".into(),
            },
        })
        .unwrap();
    };

    let make_plan = |campaign_id: &str| RetrievalPlan {
        campaign_id: campaign_id.into(),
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
            api_url: api_url.clone(),
        },
    };

    // 1. Fast & Contextual turns (strict cap = 1): OAuth 401 MUST NOT refresh or retry on the wire.
    for path in [ExecutionPath::Fast, ExecutionPath::Contextual] {
        clear_rule_cache();
        hit_paths.lock().unwrap().clear();
        seed_stale_session(&api_url);

        let mut budget = TurnRulesBudget::new(path);
        let mut trace = LookupTrace::new("oauth_cap_1");
        let outcome = rules_service::execute_batch(
            &mut budget,
            &make_plan(path.as_str()),
            None,
            "oauth_cap_1",
            &mut trace,
        )
        .await
        .unwrap();

        assert!(matches!(outcome, RetrievalOutcome::Fallback { .. }));
        assert_eq!(trace.primary.requests, 1);
        assert_eq!(
            trace.status,
            super::diagnostics::LookupStatus::Authorization
        );
        assert_eq!(budget.remaining_host_requests(), 0);
        assert_eq!(*hit_paths.lock().unwrap(), vec!["/v1/discover".to_string()]);
    }

    // 2. Deep turn (cap = 2): OAuth 401 may retry once (2 lookup requests total), exhausting
    //    the Deep host budget so a second batch is rejected with HostCapReached.
    clear_rule_cache();
    hit_paths.lock().unwrap().clear();
    seed_stale_session(&api_url);
    let mut deep_budget = TurnRulesBudget::new(ExecutionPath::Deep);
    let mut deep_trace = LookupTrace::new("oauth_cap_2");
    let deep_outcome = rules_service::execute_batch(
        &mut deep_budget,
        &make_plan("deep"),
        None,
        "oauth_cap_2",
        &mut deep_trace,
    )
    .await
    .unwrap();
    assert!(matches!(deep_outcome, RetrievalOutcome::Attached { .. }));
    assert_eq!(deep_trace.primary.requests, 2);
    assert_eq!(deep_budget.remaining_host_requests(), 0);
    let second_batch = rules_service::execute_batch(
        &mut deep_budget,
        &RetrievalPlan {
            player_text: "Lightning Arrow".into(),
            ..make_plan("deep-2")
        },
        None,
        "oauth_cap_2_second",
        &mut deep_trace,
    )
    .await;
    assert_eq!(
        second_batch,
        Err(rules_service::BatchSkipReason::HostCapReached)
    );

    // 3. Unbounded MCP caller (cap = None): OAuth 401 refreshes and retries once cleanly.
    clear_rule_cache();
    hit_paths.lock().unwrap().clear();
    seed_stale_session(&api_url);
    let mcp_outcome = rules_service::search_for_mcp(
        make_plan("mcp-oauth"),
        Some(vec!["Greater Essence of Electricity".into()]),
    )
    .await;
    assert!(matches!(mcp_outcome, RetrievalOutcome::Attached { .. }));
    assert_eq!(
        *hit_paths.lock().unwrap(),
        vec![
            "/v1/discover".to_string(),
            "/v1/auth/refresh".to_string(),
            "/v1/discover".to_string(),
        ]
    );

    server_task.abort();
    super::test_store::clear_all();
}
