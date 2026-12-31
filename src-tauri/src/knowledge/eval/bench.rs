//! Opt-in reproducible C5 benchmarks: loopback path timings and live Codex subscription A/B/C comparison.
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use super::fixtures::{FixtureHost, FixtureHostConfig, render_synthetic_atlas_png};
use super::{
    AnswerRubricScore, EvalMode, TurnObservation, TurnOutcome, atlas_eight_plan_json,
    atlas_refinement_json, poe2_job, poe2_request, score_generated_answer, summarize_buckets,
};
use crate::knowledge::citations::sources_from_evidence;
use crate::knowledge::client::{self, ApprovedEvidence, clear_rule_cache};
use crate::knowledge::diagnostics::LookupTrace;
use crate::knowledge::rules_service::{ExecutionPath, TurnRulesBudget};
use crate::knowledge::{KnowledgeSettings, PoE2RetrievalMode, RetrievalOutcome, RetrievalPlan};
use crate::memory::AnalysisRequest;
use crate::provider::planning::{codex as codex_plan, orchestrate_retrieval_with_budget};
use crate::provider::rpc::Rpc;
use crate::provider::structured::{
    StructuredParseOutcome, encode_analysis_input_with_evidence, extract_streaming_reply,
    parse_structured_output, structured_analysis_schema,
};
use crate::provider::{ActiveProviderKind, ProviderState};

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
    rubric: AnswerRubricScore,
    reply_excerpt: String,
}

#[tokio::test]
#[ignore = "reproducible C5 loopback path latency benchmark"]
async fn c5_benchmark_loopback_paths() {
    clear_rule_cache();

    let host = FixtureHost::spawn(FixtureHostConfig::default()).await;
    let dir = tempfile::tempdir().unwrap();
    let mut observations = Vec::new();
    const ITERATIONS: usize = 25;

    // 1. Fast direct discovery: 25 uncached misses + 25 revalidated HTTP 304 hits.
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
    for _ in 0..ITERATIONS {
        clear_rule_cache();
        for (cache_label, expected_trace) in [("warm_miss", "miss"), ("warm_hit", "hit")] {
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
            assert!(matches!(outcome, RetrievalOutcome::Attached { .. }));
            assert_eq!(trace.cache, expected_trace);
            observations.push(TurnObservation {
                case_id: "essence-name".into(),
                mode: EvalMode::Contextual,
                provider: "desktop_fast".into(),
                initial_path: "fast".into(),
                final_path: "fast".into(),
                cache_state: cache_label.into(),
                outcome: TurnOutcome::GroundedSuccess,
                escalated: false,
                timed_out: false,
                model_calls: 1,
                host_requests: 1,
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

    // 2. Contextual 8-option Atlas batch: 25 uncached misses + 25 revalidated HTTP 304 hits.
    let mut atlas_plan = fast_plan.clone();
    atlas_plan.campaign_id = "bench-contextual".into();
    atlas_plan.poe2_mode = Some(PoE2RetrievalMode::ContextualPilot);
    atlas_plan.player_text = "Em qual dessas opções devo focar?".into();
    atlas_plan.planned =
        crate::knowledge::planner::validate(&atlas_eight_plan_json(), &["current_image"]);
    for _ in 0..ITERATIONS {
        clear_rule_cache();
        for (cache_label, expected_trace) in [("warm_miss", "miss"), ("warm_hit", "hit")] {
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
            assert!(matches!(
                outcome,
                RetrievalOutcome::Attached {
                    evidence_count: 8,
                    ..
                }
            ));
            assert_eq!(trace.cache, expected_trace);
            observations.push(TurnObservation {
                case_id: "atlas-choice".into(),
                mode: EvalMode::Contextual,
                provider: "desktop_contextual".into(),
                initial_path: "contextual".into(),
                final_path: "contextual".into(),
                cache_state: cache_label.into(),
                outcome: TurnOutcome::GroundedSuccess,
                escalated: false,
                timed_out: false,
                model_calls: 2,
                host_requests: 1,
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

    // 3. Deep 2-batch pinned lookup: 25 uncached iterations.
    for _ in 0..ITERATIONS {
        clear_rule_cache();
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
        let ev = outcome.expect("deep lookup must attach evidence");
        observations.push(TurnObservation {
            case_id: "atlas-deep".into(),
            mode: EvalMode::Contextual,
            provider: "desktop_deep".into(),
            initial_path: "contextual".into(),
            final_path: "deep".into(),
            cache_state: "warm_miss".into(),
            outcome: TurnOutcome::GroundedSuccess,
            escalated: true,
            timed_out: false,
            model_calls: 3,
            host_requests: 2,
            planning_ms: None,
            lookup_ms: Some(ms),
            first_useful_ms: None,
            complete_ms: None,
            attached_count: sources_from_evidence(&ev).len(),
            verified_citations: 0,
            rejected_citations: 0,
        });
    }

    // 4. MCP search_game_rules shared read-only service: 25 misses + 25 HTTP 304 hits.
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
        player_text: String::new(),
        settings: KnowledgeSettings {
            enabled: true,
            api_url: host.url.clone(),
        },
    };
    let mcp_labels = Some(vec![
        "Greater Essence of Electricity".to_string(),
        "Perfect Essence of Grounding".to_string(),
    ]);
    for _ in 0..ITERATIONS {
        clear_rule_cache();
        for cache_label in ["warm_miss", "warm_hit"] {
            let mut plan_with_token = mcp_plan.clone();
            plan_with_token.planned = Some(crate::knowledge::planner::ValidatedPlan {
                intent: "explain".into(),
                missing: "none".into(),
                terms: mcp_labels.clone().unwrap(),
                groups: Vec::new(),
            });
            let mut trace = LookupTrace::new("mcp");
            let started = Instant::now();
            let outcome = client::run_lookup(
                &plan_with_token,
                Some("bench-token"),
                Duration::from_secs(6),
                &mut trace,
            )
            .await;
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            trace.finish(&outcome);
            assert!(matches!(outcome, RetrievalOutcome::Attached { .. }));
            observations.push(TurnObservation {
                case_id: "mcp-compare-essences".into(),
                mode: EvalMode::Contextual,
                provider: "mcp".into(),
                initial_path: "fast".into(),
                final_path: "fast".into(),
                cache_state: cache_label.into(),
                outcome: TurnOutcome::GroundedSuccess,
                escalated: false,
                timed_out: false,
                model_calls: 0,
                host_requests: 1,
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

    // 5. Slow-host timeout simulation: 5 iterations (degraded fallback, never grounded success).
    host.set_delay(Duration::from_millis(1_150));
    for _ in 0..5 {
        clear_rule_cache();
        host.take_captured();
        let state = ProviderState::default();
        let req = poe2_request(dir.path(), "Em qual dessas opções devo focar?", true, false);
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
        assert!(outcome.is_none());
        assert_eq!(host.take_captured().len(), 1);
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
            host_requests: 1,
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

    let buckets = summarize_buckets(&observations);
    println!(
        "C5_LOOPBACK_BENCHMARK_JSON={}",
        serde_json::to_string_pretty(&buckets).unwrap()
    );
}

fn copy_isolated_codex_home(target_home: &Path) -> Result<(), String> {
    let source = std::env::var_os("COPLAYER_CODEX_AUTH_FILE")
        .map(PathBuf::from)
        .or_else(|| {
            let home = std::env::var_os("HOME").map(PathBuf::from)?;
            let coplayer = home.join(
                "Library/Application Support/dev.coplayer.desktop/proof-0.2/runtime-home/auth.json",
            );
            if coplayer.is_file() {
                return Some(coplayer);
            }
            let default = home.join(".codex/auth.json");
            default.is_file().then_some(default)
        })
        .ok_or_else(|| "No authorized Codex subscription auth.json found".to_string())?;

    std::fs::create_dir_all(target_home).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(target_home, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }
    std::fs::copy(&source, target_home.join("auth.json")).map_err(|e| e.to_string())?;
    std::fs::write(
        target_home.join("config.toml"),
        include_str!("../../provider/runtime.toml"),
    )
    .map_err(|e| e.to_string())?;

    Ok(())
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
#[ignore = "uses verified bundled Codex runtime and authorized ChatGPT subscription on synthetic fixtures"]
async fn c5_live_codex_comparison() {
    clear_rule_cache();

    let binary = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/codex");
    assert!(
        binary.is_file(),
        "Run npm run prepare:runtime before running c5_live_codex_comparison"
    );

    let temp = tempfile::tempdir().unwrap();
    let codex_home = temp.path().join("codex-home");
    let workspace = temp.path().join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    copy_isolated_codex_home(&codex_home).expect("isolated Codex subscription auth required");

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
    assert!(
        account
            .pointer("/account/type")
            .and_then(Value::as_str)
            .is_some(),
        "ChatGPT subscription account must be authenticated"
    );

    let models = rpc
        .request("model/list", json!({"limit": 100, "includeHidden": false}))
        .await
        .unwrap();
    let model = std::env::var("COPLAYER_C5_MODEL").ok().unwrap_or_else(|| {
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
    });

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

    let mut rows = Vec::new();
    let mut observations = Vec::new();

    // Scenarios:
    // 1. Exact question (Fast path): Retrieval Off vs Legacy/Discovery (cold & warm)
    // 2. Synthetic Atlas screenshot: Retrieval Off vs Legacy vs Contextual (cold & warm)
    // 3. Repeated follow-up ("E se eu quiser vender?"): Contextual (history reuse)
    // 4. Dependent Deep comparison ("Quais essências posso encontrar em cada opção da Radiestesia de Essência?"): Contextual -> Deep
    // 5. Slow-host degraded timeout on Atlas screenshot: Contextual (degraded fallback)
    let scenarios = [
        (
            "gem-en",
            "Como funciona Lightning Arrow?",
            false,
            false,
            EvalMode::Legacy,
            true,
            false,
            false,
            "cold_miss",
        ),
        (
            "atlas-choice",
            "Em qual dessas opções devo focar?",
            true,
            false,
            EvalMode::RetrievalOff,
            false,
            false,
            false,
            "bypassed",
        ),
        (
            "atlas-choice",
            "Em qual dessas opções devo focar?",
            true,
            false,
            EvalMode::Legacy,
            true,
            false,
            false,
            "legacy_unmapped",
        ),
        (
            "atlas-choice",
            "Em qual dessas opções devo focar?",
            true,
            false,
            EvalMode::Contextual,
            true,
            true,
            false,
            "cold_miss",
        ),
        (
            "atlas-choice",
            "Em qual dessas opções devo focar?",
            true,
            false,
            EvalMode::Contextual,
            true,
            true,
            false,
            "warm_hit",
        ),
        (
            "atlas-sale",
            "E se eu quiser vender?",
            false,
            true,
            EvalMode::Contextual,
            true,
            true,
            false,
            "warm_miss",
        ),
        (
            "atlas-deep",
            "Quais essências posso encontrar em cada uma dessas opções?",
            true,
            false,
            EvalMode::Contextual,
            true,
            true,
            false,
            "cold_miss",
        ),
        (
            "atlas-slow-host",
            "Em qual dessas opções devo focar?",
            true,
            false,
            EvalMode::Contextual,
            true,
            true,
            true,
            "timeout_degraded",
        ),
    ];

    for (
        case_id,
        question,
        with_image,
        with_history,
        mode,
        kb_enabled,
        planner_on,
        slow_host,
        cache_label,
    ) in scenarios
    {
        if cache_label == "cold_miss" || cache_label == "timeout_degraded" {
            clear_rule_cache();
        }
        host.take_captured();
        host.set_delay(if slow_host {
            Duration::from_millis(7_000)
        } else {
            Duration::ZERO
        });

        let req = poe2_request(temp.path(), question, with_image, with_history);
        let poe2_mode = match mode {
            EvalMode::RetrievalOff | EvalMode::Legacy => PoE2RetrievalMode::Legacy,
            EvalMode::Contextual => PoE2RetrievalMode::ContextualPilot,
        };
        let mut job = poe2_job(req.clone(), &host.url, kb_enabled, poe2_mode);
        job.instructions = instructions.clone();
        let state = ProviderState::default();
        let epoch = state
            .register_test_analysis(&job.request_id, ActiveProviderKind::Chatgpt)
            .await;

        let planner_calls = Arc::new(AtomicU8::new(0));
        let planner_ms_acc = Arc::new(std::sync::Mutex::new(0.0f64));
        let rpc_clone = Arc::clone(&rpc);
        let model_clone = model.clone();
        let ws_clone = workspace.clone();
        let calls_ref = Arc::clone(&planner_calls);
        let pms_ref = Arc::clone(&planner_ms_acc);

        let budget = if slow_host {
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
            planner_on,
            budget,
            move |input| {
                let rpc = Arc::clone(&rpc_clone);
                let model = model_clone.clone();
                let ws = ws_clone.clone();
                let calls = Arc::clone(&calls_ref);
                let pms = Arc::clone(&pms_ref);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    let t0 = Instant::now();
                    let out = codex_plan(&rpc, &model, ws, input).await;
                    let elapsed = t0.elapsed().as_secs_f64() * 1000.0;
                    eprintln!(
                        "  c5_live_planner step={} ok={} ms={:.1}",
                        calls.load(Ordering::SeqCst),
                        out.is_some(),
                        elapsed
                    );
                    *pms.lock().unwrap() += elapsed;
                    out
                }
            },
        )
        .await
        .unwrap()
        .unwrap();
        let retrieval_total_ms = started.elapsed().as_secs_f64() * 1000.0;
        let host_reqs = host.take_captured();
        host.set_delay(Duration::ZERO);

        let ctx = LiveCodexContext {
            rpc: &rpc,
            model: &model,
            workspace: &workspace,
            instructions: &job.instructions,
        };
        let mut answer_events = event_tx.subscribe();
        let LiveAnswerOutput {
            reply,
            citations: raw_citations,
            citations_malformed,
            first_useful_ms,
            complete_ms,
        } = run_live_codex_answer(&ctx, &mut answer_events, &req, retrieved.as_ref(), started)
            .await
            .unwrap();

        let p_calls = planner_calls.load(Ordering::SeqCst);
        let p_ms_val = *planner_ms_acc.lock().unwrap();
        let planning_ms = (p_calls > 0).then_some((p_ms_val * 100.0).round() / 100.0);
        let lookup_ms = (!host_reqs.is_empty())
            .then_some(((retrieval_total_ms - p_ms_val).max(0.0) * 100.0).round() / 100.0);
        let sources = retrieved
            .as_ref()
            .map(sources_from_evidence)
            .unwrap_or_default();
        let degraded =
            slow_host || (kb_enabled && mode == EvalMode::Contextual && sources.is_empty());
        let rubric = score_generated_answer(
            case_id,
            &reply,
            &sources,
            &raw_citations,
            citations_malformed,
            degraded,
        );
        let final_path = if p_calls >= 2 || host_reqs.len() >= 2 {
            "deep"
        } else if p_calls > 0 {
            "contextual"
        } else {
            "fast"
        };
        let refinement_timed_out = p_calls >= 2 && host_reqs.len() < 2;
        let outcome = if degraded {
            TurnOutcome::DegradedFallback
        } else if rubric.supported_recommendations {
            TurnOutcome::GroundedSuccess
        } else {
            TurnOutcome::Abstained
        };

        observations.push(TurnObservation {
            case_id: case_id.into(),
            mode,
            provider: format!("chatgpt:{model}"),
            initial_path: if p_calls > 0 { "contextual" } else { "fast" }.into(),
            final_path: final_path.into(),
            cache_state: cache_label.into(),
            outcome,
            escalated: final_path == "deep",
            timed_out: slow_host || refinement_timed_out,
            model_calls: p_calls + 1,
            host_requests: host_reqs.len() as u8,
            planning_ms,
            lookup_ms,
            first_useful_ms: Some((first_useful_ms * 100.0).round() / 100.0),
            complete_ms: Some((complete_ms * 100.0).round() / 100.0),
            attached_count: sources.len(),
            verified_citations: rubric.verified_citations,
            rejected_citations: rubric.rejected_citations,
        });

        eprintln!(
            "c5_live_codex case={case_id} mode={mode:?} path={final_path} cache={cache_label} model_calls={} host_reqs={} attached={} cited={} first_ms={:.1} complete_ms={:.1}",
            p_calls + 1,
            host_reqs.len(),
            sources.len(),
            rubric.verified_citations,
            first_useful_ms,
            complete_ms
        );

        let excerpt: String = reply.chars().take(280).collect();
        rows.push(LiveComparisonRow {
            case_id: case_id.into(),
            mode,
            path: final_path.into(),
            cache_state: cache_label.into(),
            model: model.clone(),
            model_calls: p_calls + 1,
            host_requests: host_reqs.len() as u8,
            planning_ms,
            lookup_ms,
            first_useful_ms: Some((first_useful_ms * 100.0).round() / 100.0),
            complete_ms: Some((complete_ms * 100.0).round() / 100.0),
            attached_sources: sources.len(),
            raw_citations,
            rubric,
            reply_excerpt: excerpt,
        });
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
