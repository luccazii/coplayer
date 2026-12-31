//! Opt-in reproducible C5 benchmarks: loopback path timings and isolated live Codex A/B/C comparison.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU8, Ordering},
};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use super::fixtures::{
    CapturedHostRequest, FixtureHost, FixtureHostConfig, render_synthetic_atlas_png,
    write_paired_vocabulary,
};
use super::{
    AnswerRubricScore, EVAL_CACHE_GUARD, EvalMode, TurnObservation, TurnOutcome,
    atlas_eight_plan_json, atlas_refinement_json, poe2_job, poe2_request, score_generated_answer,
    summarize_buckets,
};
use crate::knowledge::citations::sources_from_evidence;
use crate::knowledge::client::{self, ApprovedEvidence, clear_rule_cache};
use crate::knowledge::diagnostics::LookupTrace;
use crate::knowledge::games::poe2::TestVocabRootGuard;
use crate::knowledge::rules_service::{self, ExecutionPath, TurnRulesBudget};
use crate::knowledge::{KnowledgeSettings, PoE2RetrievalMode, RetrievalOutcome, RetrievalPlan};
use crate::memory::AnalysisRequest;
use crate::provider::planning::{codex as codex_plan, orchestrate_retrieval_with_budget};
use crate::provider::rpc::Rpc;
use crate::provider::runtime::verify_runtime_binary;
use crate::provider::structured::{
    StructuredParseOutcome, encode_analysis_input_with_evidence, extract_streaming_reply,
    parse_structured_output, structured_analysis_schema,
};
use crate::provider::{ActiveProviderKind, ProviderState};

#[derive(Clone, Debug, Default)]
pub(super) struct PlannerStepRecord {
    pub step: u8,
    pub elapsed_ms: f64,
    pub completed: bool,
    pub declined: bool,
}

#[derive(Default)]
pub(super) struct PlannerTracker {
    steps: Mutex<Vec<PlannerStepRecord>>,
}

impl PlannerTracker {
    pub(super) fn begin_step(self: &Arc<Self>, step: u8) -> PlannerStepGuard {
        PlannerStepGuard {
            tracker: Arc::clone(self),
            step,
            started: Instant::now(),
            completed: false,
            declined: false,
        }
    }

    pub(super) fn snapshot(&self) -> Vec<PlannerStepRecord> {
        self.steps.lock().unwrap().clone()
    }
}

pub(super) struct PlannerStepGuard {
    tracker: Arc<PlannerTracker>,
    step: u8,
    started: Instant,
    completed: bool,
    declined: bool,
}

impl PlannerStepGuard {
    pub(super) fn finish(&mut self, output: Option<&str>) {
        self.completed = true;
        self.declined = output.is_some_and(is_explicit_refinement_decline);
    }
}

impl Drop for PlannerStepGuard {
    fn drop(&mut self) {
        let elapsed_ms = (self.started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
        self.tracker.steps.lock().unwrap().push(PlannerStepRecord {
            step: self.step,
            elapsed_ms,
            completed: self.completed,
            declined: self.declined,
        });
    }
}

pub(super) fn is_explicit_refinement_decline(raw: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return false;
    };

    value.get("escalate").and_then(Value::as_bool) == Some(false)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct ObservedRetrievalClassification {
    pub final_path: String,
    pub cache_state: String,
    pub escalated: bool,
    pub refinement_declined: bool,
    pub refinement_timed_out: bool,
    pub lookup_timed_out: bool,
    pub partial_evidence: bool,
    pub degraded: bool,
}

pub(super) fn classify_observed_retrieval(
    steps: &[PlannerStepRecord],
    host_reqs: &[CapturedHostRequest],
    retrieved: Option<&ApprovedEvidence>,
    kb_enabled: bool,
    mode: EvalMode,
) -> ObservedRetrievalClassification {
    let step2 = steps.iter().find(|record| record.step >= 2);
    let refinement_declined = step2.is_some_and(|record| record.completed && record.declined);
    let refinement_timed_out = step2.is_some_and(|record| !record.completed);
    let planning_timed_out = steps
        .iter()
        .any(|record| record.step == 1 && !record.completed);
    let host_incomplete = host_reqs.iter().any(|req| req.incomplete)
        || retrieved
            .and_then(|ev| ev.versioned.as_ref())
            .is_some_and(|versioned| versioned.incomplete);
    let host_client_timeout = host_reqs.iter().any(|req| req.status == 0);
    let lookup_timed_out = host_client_timeout || host_incomplete;

    let escalated = host_reqs.len() >= 2 || refinement_timed_out || refinement_declined;
    let final_path = if escalated {
        "deep"
    } else if !steps.is_empty() {
        "contextual"
    } else {
        "fast"
    };

    let cache_state = if !kb_enabled {
        "bypassed"
    } else if lookup_timed_out || planning_timed_out || refinement_timed_out {
        "timeout_degraded"
    } else if host_reqs.is_empty() {
        if mode == EvalMode::Legacy {
            "legacy_unmapped"
        } else {
            "unmapped"
        }
    } else if host_reqs.iter().all(|req| req.status == 304) {
        "warm_hit_304"
    } else if host_reqs.iter().any(|req| req.status == 304)
        && host_reqs.iter().any(|req| req.status == 200)
    {
        "mixed_hit_miss"
    } else if host_reqs.iter().any(|req| req.status == 409) {
        "conflict_409"
    } else if host_reqs
        .iter()
        .any(|req| req.status == 404 || req.status == 405)
    {
        "legacy_fallback"
    } else {
        "miss_200"
    };

    let empty_contextual = kb_enabled && mode == EvalMode::Contextual && retrieved.is_none();
    let degraded =
        planning_timed_out || refinement_timed_out || lookup_timed_out || empty_contextual;

    ObservedRetrievalClassification {
        final_path: final_path.into(),
        cache_state: cache_state.into(),
        escalated,
        refinement_declined,
        refinement_timed_out,
        lookup_timed_out,
        partial_evidence: host_incomplete,
        degraded,
    }
}

/// Resolves an explicit isolated Codex home without falling back to global `~/.codex`
/// or copying credential files into temporary directories.
pub(super) fn resolve_isolated_codex_home(
    explicit_home: Option<&Path>,
    user_home: Option<&Path>,
) -> Result<PathBuf, String> {
    let Some(candidate) = explicit_home.filter(|path| !path.as_os_str().is_empty()) else {
        return Err(
            "Set COPLAYER_CODEX_HOME to an isolated Coplayer Codex home; global ~/.codex fallback is disabled."
                .into(),
        );
    };

    let canonical = std::fs::canonicalize(candidate)
        .map_err(|_| "COPLAYER_CODEX_HOME does not exist or is unreadable.".to_string())?;
    if !canonical.is_dir() {
        return Err("COPLAYER_CODEX_HOME must be a directory.".into());
    }

    if let Some(home) = user_home {
        let global_codex = home.join(".codex");
        if let Ok(canonical_global) = std::fs::canonicalize(&global_codex)
            && (canonical == canonical_global || canonical.starts_with(&canonical_global))
        {
            return Err(
                "Refusing to use global ~/.codex directory for isolated evaluation.".into(),
            );
        }
    }

    if !canonical.join("auth.json").is_file() {
        return Err("COPLAYER_CODEX_HOME must contain an isolated auth.json file.".into());
    }

    Ok(canonical)
}

/// Enforces ChatGPT subscription authentication only (rejects API keys and unauthenticated states).
pub(super) fn require_chatgpt_subscription_account(account_response: &Value) -> Result<(), String> {
    let account_type = account_response
        .pointer("/account/type")
        .and_then(Value::as_str);

    if account_type != Some("chatgpt") {
        return Err(format!(
            "Live evaluation requires a ChatGPT subscription account (account.type == \"chatgpt\"), found {account_type:?}."
        ));
    }

    Ok(())
}

#[derive(Serialize)]
struct LiveComparisonRow {
    case_id: String,
    mode: EvalMode,
    path: String,
    cache_state: String,
    model: String,
    model_calls: u8,
    host_requests: u8,
    planning_ms: Option<f64>,
    lookup_ms: Option<f64>,
    first_useful_ms: Option<f64>,
    complete_ms: Option<f64>,
    attached_sources: usize,
    raw_citations: Vec<String>,
    classification: ObservedRetrievalClassification,
    rubric: AnswerRubricScore,
    reply_excerpt: String,
}

#[tokio::test]
#[ignore = "reproducible C5 loopback path latency benchmark"]
async fn c5_benchmark_loopback_paths() {
    let _guard = EVAL_CACHE_GUARD.lock().await;
    clear_rule_cache();

    let host = FixtureHost::spawn(FixtureHostConfig::default()).await;
    let dir = tempfile::tempdir().unwrap();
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
            (
                "perfect_essence_of_grounding",
                vec!["Perfect Essence of Grounding"],
            ),
        ]),
        vec!["lightning_arrow"],
    );
    let _vocab_guard = TestVocabRootGuard::install(dir.path().to_path_buf());

    let mut observations = Vec::new();
    const ITERATIONS: usize = 25;

    bench_fast_discovery(&host, ITERATIONS, &mut observations).await;
    bench_contextual_atlas(&host, ITERATIONS, &mut observations).await;
    bench_deep_pinned(&host, dir.path(), ITERATIONS, &mut observations).await;
    bench_mcp_service(&host, ITERATIONS, &mut observations).await;
    bench_slow_host_timeouts(&host, dir.path(), 5, &mut observations).await;

    let buckets = summarize_buckets(&observations);
    println!(
        "C5_LOOPBACK_BENCHMARK_JSON={}",
        serde_json::to_string_pretty(&buckets).unwrap()
    );
}

async fn bench_fast_discovery(
    host: &FixtureHost,
    iterations: usize,
    observations: &mut Vec<TurnObservation>,
) {
    let fast_plan = RetrievalPlan {
        campaign_id: "bench-fast".into(),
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
            api_url: host.url.clone(),
        },
    };

    for _ in 0..iterations {
        clear_rule_cache();
        for expected_status in [200u16, 304u16] {
            host.take_captured();
            let mut trace = LookupTrace::new("bench_fast");
            let started = Instant::now();
            let outcome = client::run_lookup(
                &fast_plan,
                Some("bench-token"),
                Duration::from_secs(6),
                &mut trace,
            )
            .await;
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            trace.finish(&outcome);
            let reqs = host.take_captured();
            assert!(matches!(outcome, RetrievalOutcome::Attached { .. }));
            assert_eq!(reqs.len(), 1);
            assert_eq!(reqs[0].status, expected_status);

            let cache_state = if expected_status == 304 {
                "warm_hit_304"
            } else {
                "warm_miss_200"
            };
            observations.push(TurnObservation {
                case_id: "essence-name".into(),
                mode: EvalMode::Contextual,
                provider: "desktop_fast".into(),
                initial_path: "fast".into(),
                final_path: "fast".into(),
                cache_state: cache_state.into(),
                outcome: TurnOutcome::GroundedSuccess,
                escalated: false,
                timed_out: false,
                model_calls: 1,
                host_requests: reqs.len() as u8,
                planning_ms: None,
                lookup_ms: Some(ms),
                first_useful_ms: None,
                complete_ms: None,
                attached_count: trace.evidence as usize,
                verified_citations: 0,
                rejected_citations: 0,
            });
        }
    }
}

async fn bench_contextual_atlas(
    host: &FixtureHost,
    iterations: usize,
    observations: &mut Vec<TurnObservation>,
) {
    let atlas_plan = RetrievalPlan {
        campaign_id: "bench-contextual".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: crate::knowledge::planner::validate(&atlas_eight_plan_json(), &["current_image"]),
        poe2_mode: Some(PoE2RetrievalMode::ContextualPilot),
        game_id: Some("poe2".into()),
        game_version: "1.0.1.2.2".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: "Em qual dessas opções devo focar?".into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: host.url.clone(),
        },
    };

    for _ in 0..iterations {
        clear_rule_cache();
        for expected_status in [200u16, 304u16] {
            host.take_captured();
            let mut trace = LookupTrace::new("bench_contextual");
            let started = Instant::now();
            let outcome = client::run_lookup(
                &atlas_plan,
                Some("bench-token"),
                Duration::from_secs(6),
                &mut trace,
            )
            .await;
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            trace.finish(&outcome);
            let reqs = host.take_captured();
            assert!(matches!(
                outcome,
                RetrievalOutcome::Attached {
                    evidence_count: 8,
                    ..
                }
            ));
            assert_eq!(reqs.len(), 1);
            assert_eq!(reqs[0].status, expected_status);

            let cache_state = if expected_status == 304 {
                "warm_hit_304"
            } else {
                "warm_miss_200"
            };
            observations.push(TurnObservation {
                case_id: "atlas-choice".into(),
                mode: EvalMode::Contextual,
                provider: "desktop_contextual".into(),
                initial_path: "contextual".into(),
                final_path: "contextual".into(),
                cache_state: cache_state.into(),
                outcome: TurnOutcome::GroundedSuccess,
                escalated: false,
                timed_out: false,
                model_calls: 2,
                host_requests: reqs.len() as u8,
                planning_ms: None,
                lookup_ms: Some(ms),
                first_useful_ms: None,
                complete_ms: None,
                attached_count: 8,
                verified_citations: 0,
                rejected_citations: 0,
            });
        }
    }
}

async fn bench_deep_pinned(
    host: &FixtureHost,
    dir: &Path,
    iterations: usize,
    observations: &mut Vec<TurnObservation>,
) {
    for _ in 0..iterations {
        clear_rule_cache();
        host.take_captured();
        let state = ProviderState::default();
        let req = poe2_request(
            dir,
            "Quais essências posso encontrar em cada uma dessas opções?",
            true,
            false,
        );
        let mut job = poe2_job(req, &host.url, true, PoE2RetrievalMode::ContextualPilot);
        let epoch = state
            .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
            .await;
        let step = Arc::new(AtomicU8::new(0));
        let step_ref = Arc::clone(&step);
        let started = Instant::now();
        let outcome = orchestrate_retrieval_with_budget(
            &state,
            epoch,
            &mut job,
            Some("bench-token"),
            true,
            TurnRulesBudget::new(ExecutionPath::Fast),
            move |_| {
                let n = step_ref.fetch_add(1, Ordering::SeqCst);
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
        .unwrap();
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let reqs = host.take_captured();
        let ev = outcome.expect("deep lookup must attach evidence");
        assert_eq!(reqs.len(), 2);

        observations.push(TurnObservation {
            case_id: "atlas-deep".into(),
            mode: EvalMode::Contextual,
            provider: "desktop_deep".into(),
            initial_path: "contextual".into(),
            final_path: "deep".into(),
            cache_state: "warm_miss_200".into(),
            outcome: TurnOutcome::GroundedSuccess,
            escalated: true,
            timed_out: false,
            model_calls: 3,
            host_requests: reqs.len() as u8,
            planning_ms: None,
            lookup_ms: Some(ms),
            first_useful_ms: None,
            complete_ms: None,
            attached_count: sources_from_evidence(&ev).len(),
            verified_citations: 0,
            rejected_citations: 0,
        });
    }
}

async fn bench_mcp_service(
    host: &FixtureHost,
    iterations: usize,
    observations: &mut Vec<TurnObservation>,
) {
    let mcp_plan = RetrievalPlan {
        campaign_id: "bench-mcp".into(),
        expected_snapshot_id: None,
        planning_us: None,
        planned: None,
        poe2_mode: Some(PoE2RetrievalMode::ContextualPilot),
        game_id: Some("poe2".into()),
        game_version: "1.0.1.2.2".into(),
        active_dlcs: Vec::new(),
        no_dlcs_confirmed: true,
        player_text: "Compare essas opções".into(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: host.url.clone(),
        },
    };
    let mcp_labels = Some(vec![
        "Greater Essence of Electricity".to_string(),
        "Perfect Essence of Grounding".to_string(),
    ]);

    for _ in 0..iterations {
        clear_rule_cache();
        for expected_status in [200u16, 304u16] {
            host.take_captured();
            let started = Instant::now();
            let outcome = rules_service::search_for_mcp_with_token(
                mcp_plan.clone(),
                mcp_labels.clone(),
                Some("bench-token"),
            )
            .await;
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            let reqs = host.take_captured();
            let RetrievalOutcome::Attached { evidence_count, .. } = outcome else {
                panic!("search_for_mcp must attach evidence: {outcome:?}");
            };
            assert_eq!(reqs.len(), 1);
            assert_eq!(reqs[0].status, expected_status);

            let cache_state = if expected_status == 304 {
                "warm_hit_304"
            } else {
                "warm_miss_200"
            };
            observations.push(TurnObservation {
                case_id: "mcp-compare-essences".into(),
                mode: EvalMode::Contextual,
                provider: "mcp".into(),
                initial_path: "fast".into(),
                final_path: "fast".into(),
                cache_state: cache_state.into(),
                outcome: TurnOutcome::GroundedSuccess,
                escalated: false,
                timed_out: false,
                model_calls: 0,
                host_requests: reqs.len() as u8,
                planning_ms: None,
                lookup_ms: Some(ms),
                first_useful_ms: None,
                complete_ms: None,
                attached_count: evidence_count as usize,
                verified_citations: 0,
                rejected_citations: 0,
            });
        }
    }

    // Also exercise search_for_mcp in Legacy mode with generic question + labels (strict /v1/search).
    let mut legacy_mcp_plan = mcp_plan;
    legacy_mcp_plan.poe2_mode = Some(PoE2RetrievalMode::Legacy);
    for _ in 0..iterations {
        host.take_captured();
        let started = Instant::now();
        let outcome = rules_service::search_for_mcp_with_token(
            legacy_mcp_plan.clone(),
            mcp_labels.clone(),
            Some("bench-token"),
        )
        .await;
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let reqs = host.take_captured();
        let RetrievalOutcome::Attached { evidence_count, .. } = outcome else {
            panic!("legacy search_for_mcp must preserve labels: {outcome:?}");
        };
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].path, "/v1/search");

        observations.push(TurnObservation {
            case_id: "mcp-legacy-labels".into(),
            mode: EvalMode::Legacy,
            provider: "mcp_legacy".into(),
            initial_path: "fast".into(),
            final_path: "fast".into(),
            cache_state: "legacy_search".into(),
            outcome: TurnOutcome::GroundedSuccess,
            escalated: false,
            timed_out: false,
            model_calls: 0,
            host_requests: reqs.len() as u8,
            planning_ms: None,
            lookup_ms: Some(ms),
            first_useful_ms: None,
            complete_ms: None,
            attached_count: evidence_count as usize,
            verified_citations: 0,
            rejected_citations: 0,
        });
    }
}

async fn bench_slow_host_timeouts(
    host: &FixtureHost,
    dir: &Path,
    iterations: usize,
    observations: &mut Vec<TurnObservation>,
) {
    host.set_delay(Duration::from_millis(1_500));
    for _ in 0..iterations {
        clear_rule_cache();
        host.take_captured();
        let state = ProviderState::default();
        let req = poe2_request(dir, "Em qual dessas opções devo focar?", true, false);
        let mut job = poe2_job(req, &host.url, true, PoE2RetrievalMode::ContextualPilot);
        let epoch = state
            .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
            .await;
        let tight = TurnRulesBudget::with_timings(
            ExecutionPath::Contextual,
            Duration::from_millis(3_900),
            Duration::from_millis(4_500),
            Duration::from_millis(3_000),
        );
        let started = Instant::now();
        let outcome = orchestrate_retrieval_with_budget(
            &state,
            epoch,
            &mut job,
            Some("bench-token"),
            true,
            tight,
            |_| async { Some(atlas_eight_plan_json()) },
        )
        .await
        .unwrap()
        .unwrap();
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let reqs = host.take_captured();
        assert!(outcome.is_none());
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].status, 0);

        observations.push(TurnObservation {
            case_id: "atlas-slow-host".into(),
            mode: EvalMode::Contextual,
            provider: "desktop_contextual".into(),
            initial_path: "contextual".into(),
            final_path: "contextual".into(),
            cache_state: "timeout_degraded".into(),
            outcome: TurnOutcome::DegradedFallback,
            escalated: false,
            timed_out: true,
            model_calls: 2,
            host_requests: reqs.len() as u8,
            planning_ms: None,
            lookup_ms: Some(ms),
            first_useful_ms: None,
            complete_ms: None,
            attached_count: 0,
            verified_citations: 0,
            rejected_citations: 0,
        });
    }
    host.set_delay(Duration::ZERO);
}

struct LiveCodexContext<'a> {
    rpc: &'a Arc<Rpc>,
    model: &'a str,
    workspace: &'a Path,
    instructions: &'a str,
}

struct LiveAnswerOutput {
    reply: String,
    citations: Vec<String>,
    citations_malformed: bool,
    first_useful_ms: f64,
    complete_ms: f64,
}

async fn run_live_codex_answer(
    ctx: &LiveCodexContext<'_>,
    events: &mut tokio::sync::broadcast::Receiver<Value>,
    request: &AnalysisRequest,
    evidence: Option<&ApprovedEvidence>,
    started: Instant,
) -> Result<LiveAnswerOutput, String> {
    let thread = ctx
        .rpc
        .request(
            "thread/start",
            json!({
                "model": ctx.model,
                "modelProvider": "openai",
                "cwd": ctx.workspace,
                "approvalPolicy": "never",
                "sandbox": "read-only",
                "ephemeral": true,
                "baseInstructions": ctx.instructions
            }),
        )
        .await?;
    let thread_id = thread
        .pointer("/thread/id")
        .and_then(Value::as_str)
        .ok_or("missing thread id")?
        .to_owned();

    let items = encode_analysis_input_with_evidence(request, evidence);
    let reply = ctx
        .rpc
        .request(
            "turn/start",
            json!({
                "threadId": thread_id,
                "input": items,
                "outputSchema": structured_analysis_schema(),
                "approvalPolicy": "never",
                "sandboxPolicy": {"type": "readOnly", "networkAccess": false}
            }),
        )
        .await?;
    let turn_id = reply
        .pointer("/turn/id")
        .and_then(Value::as_str)
        .ok_or("missing turn id")?
        .to_owned();

    let mut raw_stream = String::new();
    let mut final_item_text: Option<String> = None;
    let mut first_useful_ms: Option<f64> = None;

    loop {
        let event = match tokio::time::timeout(Duration::from_secs(90), events.recv()).await {
            Ok(Ok(ev)) => ev,
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => {
                return Err("codex event stream ended unexpectedly".into());
            }
            Err(_) => return Err("live codex turn timed out".to_string()),
        };
        let params = &event["params"];
        let event_thread = params["threadId"].as_str();
        let event_turn = params
            .get("turnId")
            .or_else(|| params.pointer("/turn/id"))
            .and_then(Value::as_str);
        if event_thread != Some(thread_id.as_str()) || event_turn != Some(turn_id.as_str()) {
            continue;
        }

        match event["method"].as_str() {
            Some("item/agentMessage/delta") => {
                let delta = params["delta"].as_str().unwrap_or_default();
                raw_stream.push_str(delta);
                if first_useful_ms.is_none() {
                    let preview = extract_streaming_reply(&raw_stream);
                    if preview.chars().any(char::is_alphanumeric) {
                        first_useful_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                    }
                }
            }
            Some("item/completed")
                if params["item"]["type"] == "agentMessage"
                    && params["item"]["phase"] != "commentary" =>
            {
                final_item_text = params["item"]["text"].as_str().map(str::to_owned);
            }
            Some("turn/completed") => {
                let complete_ms = started.elapsed().as_secs_f64() * 1000.0;
                let final_raw = final_item_text.unwrap_or(raw_stream);
                let first_ms = first_useful_ms.unwrap_or(complete_ms);
                return match parse_structured_output(&final_raw) {
                    StructuredParseOutcome::Valid {
                        reply,
                        citations,
                        citations_malformed,
                        ..
                    }
                    | StructuredParseOutcome::MalformedProposals {
                        reply,
                        citations,
                        citations_malformed,
                        ..
                    } => Ok(LiveAnswerOutput {
                        reply,
                        citations,
                        citations_malformed,
                        first_useful_ms: first_ms,
                        complete_ms,
                    }),
                    StructuredParseOutcome::InvalidOutput(err) => Err(err),
                };
            }
            Some("error") => return Err(format!("codex error event: {params}")),
            _ => {}
        }
    }
}

#[tokio::test]
#[ignore = "uses verified bundled Codex runtime and explicit isolated COPLAYER_CODEX_HOME subscription on synthetic fixtures"]
async fn c5_live_codex_comparison() {
    let _guard = EVAL_CACHE_GUARD.lock().await;
    clear_rule_cache();

    let binary = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/codex");
    verify_runtime_binary(&binary).expect("verified pinned Codex runtime binary required");

    let explicit_home = std::env::var_os("COPLAYER_CODEX_HOME").map(PathBuf::from);
    let user_home = std::env::var_os("HOME").map(PathBuf::from);
    let codex_home = resolve_isolated_codex_home(explicit_home.as_deref(), user_home.as_deref())
        .expect("explicit isolated COPLAYER_CODEX_HOME required");

    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path().join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();

    let (rpc, mut raw_events) = Rpc::spawn(&binary, &codex_home, &workspace).unwrap();
    let (event_tx, _) = tokio::sync::broadcast::channel::<Value>(4096);
    let tx_clone = event_tx.clone();
    let drain_handle = tokio::spawn(async move {
        while let Some(event) = raw_events.recv().await {
            let _ = tx_clone.send(event);
        }
    });
    rpc.request(
        "initialize",
        json!({"clientInfo":{"name":"coplayer-c5-eval","title":"Coplayer C5","version":"0.1.0"},"capabilities":{"experimentalApi":false}}),
    )
    .await
    .unwrap();
    rpc.notify("initialized").await.unwrap();

    let account = rpc
        .request("account/read", json!({"refreshToken": false}))
        .await
        .unwrap();
    require_chatgpt_subscription_account(&account)
        .expect("ChatGPT subscription account required; paid API keys are forbidden");

    let models = rpc
        .request("model/list", json!({"limit": 100, "includeHidden": false}))
        .await
        .unwrap();
    let model = select_vision_model(&models);
    let host = FixtureHost::spawn(FixtureHostConfig::default()).await;
    let game = crate::game::GameSelection::Builtin {
        game_id: "poe2".into(),
    }
    .resolve()
    .unwrap();
    let instructions = crate::game::compose_instructions(&game, crate::i18n::Locale::PtBr);

    let atlas_png = render_synthetic_atlas_png();
    std::fs::write(
        temp.path().join("synthetic-atlas-essence-dowsing.png"),
        &atlas_png,
    )
    .unwrap();

    let harness = LiveHarness {
        rpc: &rpc,
        event_tx: &event_tx,
        host: &host,
        model: &model,
        workspace: &workspace,
        fixture_dir: temp.path(),
        instructions: &instructions,
    };
    let mut rows = Vec::new();
    let mut observations = Vec::new();
    for spec in live_scenarios() {
        let (row, obs) = run_single_live_scenario(&harness, spec).await;
        rows.push(row);
        observations.push(obs);
    }

    rpc.stop().await;
    drain_handle.abort();

    let report = json!({
        "model": model,
        "rows": rows,
        "buckets": summarize_buckets(&observations),
    });
    println!(
        "C5_LIVE_CODEX_REPORT_JSON={}",
        serde_json::to_string_pretty(&report).unwrap()
    );
}

#[derive(Clone, Copy)]
struct LiveScenarioSpec {
    case_id: &'static str,
    question: &'static str,
    with_image: bool,
    with_history: bool,
    mode: EvalMode,
    kb_enabled: bool,
    planner_on: bool,
    slow_host: bool,
    reset_cache: bool,
}

fn live_scenarios() -> [LiveScenarioSpec; 8] {
    [
        LiveScenarioSpec {
            case_id: "gem-en",
            question: "Como funciona Lightning Arrow?",
            with_image: false,
            with_history: false,
            mode: EvalMode::Legacy,
            kb_enabled: true,
            planner_on: false,
            slow_host: false,
            reset_cache: true,
        },
        LiveScenarioSpec {
            case_id: "atlas-choice",
            question: "Em qual dessas opções devo focar?",
            with_image: true,
            with_history: false,
            mode: EvalMode::RetrievalOff,
            kb_enabled: false,
            planner_on: false,
            slow_host: false,
            reset_cache: false,
        },
        LiveScenarioSpec {
            case_id: "atlas-choice",
            question: "Em qual dessas opções devo focar?",
            with_image: true,
            with_history: false,
            mode: EvalMode::Legacy,
            kb_enabled: true,
            planner_on: false,
            slow_host: false,
            reset_cache: false,
        },
        LiveScenarioSpec {
            case_id: "atlas-choice",
            question: "Em qual dessas opções devo focar?",
            with_image: true,
            with_history: false,
            mode: EvalMode::Contextual,
            kb_enabled: true,
            planner_on: true,
            slow_host: false,
            reset_cache: true,
        },
        LiveScenarioSpec {
            case_id: "atlas-choice",
            question: "Em qual dessas opções devo focar?",
            with_image: true,
            with_history: false,
            mode: EvalMode::Contextual,
            kb_enabled: true,
            planner_on: true,
            slow_host: false,
            reset_cache: false,
        },
        LiveScenarioSpec {
            case_id: "atlas-sale",
            question: "E se eu quiser vender?",
            with_image: false,
            with_history: true,
            mode: EvalMode::Contextual,
            kb_enabled: true,
            planner_on: true,
            slow_host: false,
            reset_cache: false,
        },
        LiveScenarioSpec {
            case_id: "atlas-deep",
            question: "Quais essências posso encontrar em cada uma dessas opções?",
            with_image: true,
            with_history: false,
            mode: EvalMode::Contextual,
            kb_enabled: true,
            planner_on: true,
            slow_host: false,
            reset_cache: true,
        },
        LiveScenarioSpec {
            case_id: "atlas-slow-host",
            question: "Em qual dessas opções devo focar?",
            with_image: true,
            with_history: false,
            mode: EvalMode::Contextual,
            kb_enabled: true,
            planner_on: true,
            slow_host: true,
            reset_cache: true,
        },
    ]
}

fn select_vision_model(models: &Value) -> String {
    if let Ok(model) = std::env::var("COPLAYER_C5_MODEL") {
        return model;
    }

    models["data"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|m| {
            m["isDefault"].as_bool().unwrap_or(false)
                && m["inputModalities"]
                    .as_array()
                    .is_some_and(|modes| modes.iter().any(|x| x.as_str() == Some("image")))
        })
        .or_else(|| {
            models["data"].as_array().into_iter().flatten().find(|m| {
                m["inputModalities"]
                    .as_array()
                    .is_some_and(|modes| modes.iter().any(|x| x.as_str() == Some("image")))
            })
        })
        .and_then(|m| m["model"].as_str())
        .expect("vision-capable model")
        .to_owned()
}

struct LiveHarness<'a> {
    rpc: &'a Arc<Rpc>,
    event_tx: &'a tokio::sync::broadcast::Sender<Value>,
    host: &'a FixtureHost,
    model: &'a str,
    workspace: &'a Path,
    fixture_dir: &'a Path,
    instructions: &'a str,
}

async fn run_single_live_scenario(
    harness: &LiveHarness<'_>,
    spec: LiveScenarioSpec,
) -> (LiveComparisonRow, TurnObservation) {
    if spec.reset_cache {
        clear_rule_cache();
    }
    harness.host.take_captured();
    harness.host.set_delay(if spec.slow_host {
        Duration::from_millis(7_000)
    } else {
        Duration::ZERO
    });

    let req = poe2_request(
        harness.fixture_dir,
        spec.question,
        spec.with_image,
        spec.with_history,
    );
    let poe2_mode = match spec.mode {
        EvalMode::RetrievalOff | EvalMode::Legacy => PoE2RetrievalMode::Legacy,
        EvalMode::Contextual => PoE2RetrievalMode::ContextualPilot,
    };
    let mut job = poe2_job(req.clone(), &harness.host.url, spec.kb_enabled, poe2_mode);
    job.instructions = harness.instructions.to_owned();
    let state = ProviderState::default();
    let epoch = state
        .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
        .await;

    let step_counter = Arc::new(AtomicU8::new(0));
    let tracker = Arc::new(PlannerTracker::default());
    let rpc_clone = Arc::clone(harness.rpc);
    let model_clone = harness.model.to_owned();
    let ws_clone = harness.workspace.to_path_buf();
    let counter_ref = Arc::clone(&step_counter);
    let tracker_ref = Arc::clone(&tracker);

    let budget = if spec.slow_host {
        TurnRulesBudget::with_timings(
            ExecutionPath::Contextual,
            Duration::from_millis(8_000),
            Duration::from_millis(10_000),
            Duration::from_millis(3_000),
        )
    } else {
        TurnRulesBudget::new(ExecutionPath::Fast)
    };

    let started = Instant::now();
    let retrieved = orchestrate_retrieval_with_budget(
        &state,
        epoch,
        &mut job,
        Some("c5-live-token"),
        spec.planner_on,
        budget,
        move |input| {
            let rpc = Arc::clone(&rpc_clone);
            let model = model_clone.clone();
            let ws = ws_clone.clone();
            let step = counter_ref.fetch_add(1, Ordering::SeqCst) + 1;
            let tracker = Arc::clone(&tracker_ref);
            async move {
                let mut guard = tracker.begin_step(step);
                let out = codex_plan(&rpc, &model, ws, input).await;
                guard.finish(out.as_deref());
                out
            }
        },
    )
    .await
    .unwrap()
    .unwrap();
    let retrieval_total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let host_reqs = harness.host.take_captured();
    harness.host.set_delay(Duration::ZERO);

    let steps = tracker.snapshot();
    let classification = classify_observed_retrieval(
        &steps,
        &host_reqs,
        retrieved.as_ref(),
        spec.kb_enabled,
        spec.mode,
    );

    let ctx = LiveCodexContext {
        rpc: harness.rpc,
        model: harness.model,
        workspace: harness.workspace,
        instructions: &job.instructions,
    };
    let mut answer_events = harness.event_tx.subscribe();
    let LiveAnswerOutput {
        reply,
        citations: raw_citations,
        citations_malformed,
        first_useful_ms,
        complete_ms,
    } = run_live_codex_answer(&ctx, &mut answer_events, &req, retrieved.as_ref(), started)
        .await
        .unwrap();

    let planning_sum: f64 = steps.iter().map(|s| s.elapsed_ms).sum();
    let planning_ms = (!steps.is_empty()).then_some((planning_sum * 100.0).round() / 100.0);
    let lookup_ms = (!host_reqs.is_empty())
        .then_some(((retrieval_total_ms - planning_sum).max(0.0) * 100.0).round() / 100.0);
    let sources = retrieved
        .as_ref()
        .map(sources_from_evidence)
        .unwrap_or_default();
    let evidence_corpus = super::evidence_corpus_text(retrieved.as_ref());
    let rubric = score_generated_answer(
        spec.case_id,
        &reply,
        &sources,
        &evidence_corpus,
        &raw_citations,
        citations_malformed,
        classification.degraded,
    );
    let outcome = if classification.degraded {
        TurnOutcome::DegradedFallback
    } else if rubric.supported_recommendations {
        TurnOutcome::GroundedSuccess
    } else {
        TurnOutcome::Abstained
    };

    let obs = TurnObservation {
        case_id: spec.case_id.into(),
        mode: spec.mode,
        provider: format!("chatgpt:{}", harness.model),
        initial_path: if !steps.is_empty() {
            "contextual"
        } else {
            "fast"
        }
        .into(),
        final_path: classification.final_path.clone(),
        cache_state: classification.cache_state.clone(),
        outcome,
        escalated: classification.escalated,
        timed_out: classification.lookup_timed_out || classification.refinement_timed_out,
        model_calls: steps.len() as u8 + 1,
        host_requests: host_reqs.len() as u8,
        planning_ms,
        lookup_ms,
        first_useful_ms: Some((first_useful_ms * 100.0).round() / 100.0),
        complete_ms: Some((complete_ms * 100.0).round() / 100.0),
        attached_count: sources.len(),
        verified_citations: rubric.verified_citations,
        rejected_citations: rubric.rejected_citations,
    };

    let row = LiveComparisonRow {
        case_id: spec.case_id.into(),
        mode: spec.mode,
        path: classification.final_path.clone(),
        cache_state: classification.cache_state.clone(),
        model: harness.model.to_owned(),
        model_calls: steps.len() as u8 + 1,
        host_requests: host_reqs.len() as u8,
        planning_ms,
        lookup_ms,
        first_useful_ms: Some((first_useful_ms * 100.0).round() / 100.0),
        complete_ms: Some((complete_ms * 100.0).round() / 100.0),
        attached_sources: sources.len(),
        raw_citations,
        classification,
        rubric,
        reply_excerpt: reply.chars().take(280).collect(),
    };

    (row, obs)
}
