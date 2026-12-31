# Contextual Retrieval — C5 Pilot Evaluation and Rollback Rehearsal

This report documents Phase 5 (**C5**) evaluation, latency and cost analysis, compatibility checks, and rollback rehearsal for Coplayer's Path of Exile 2 (`poe2`, exact revision `1.0.1.2.2`) contextual retrieval pilot.

**Rollout state:** Contextual planning remains **disabled by default** (`COPLAYER_POE2_PLANNER` unset). Switching between rollout and legacy kill-switch modes (`COPLAYER_POE2_PLANNER`, `COPLAYER_POE2_RETRIEVAL_MODE=legacy`) requires **restarting Coplayer** because environment variables are read by the desktop process without a live UI toggle. No production deployment, default activation, private campaign data, or paid API calls were performed.

## 1. Provisional H5 Content Host Reference Timings (Separate from End-to-End Provider Timings)

Integrated from `coplayer-content-host` PR [#18](https://github.com/luccazii/coplayer-content-host/pull/18) (commit `44a7765172214faf957d7eae61612d42cb0b2050`, replacing superseded commit `64f290c4`). **Status: provisional host timings only while a further H5 scoring rerun is underway.** Do not treat these synthetic host benchmarks as H5 quality acceptance, final hybrid-scoring sign-off, or planner routing validation. Measured locally on macOS Apple Silicon against a disposable PostgreSQL 17 + `pgvector 1.0.0` database using the release server binary (`server/target/release/server`) on the full PoE2 `1.0.1.2.2` RePoE snapshot (9,761 approved notes, 19,262 labels, commit `cc38b76790fe8acd7443188a16d52139c8c7eba8`). Host measurements exclude WAN TLS, desktop vocabulary loading, provider vision/text inference, and overlay rendering.

| Host workload (`timeout_ms: 4000`) | Cache / process state | Samples | p50 (ms) | p95 (ms) | Timeout rate |
| --- | --- | ---: | ---: | ---: | ---: |
| Single strict `/v1/search` (`lightning_arrow`) | Cold process | 5 | 248.72 | 254.68 | 0.0% |
| Single strict `/v1/search` | Warm miss | 20 | 33.68 | 47.37 | 0.0% |
| Single strict `/v1/search` | Warm hit (200) | 20 | 5.49 | 7.30 | 0.0% |
| Single `/v1/discover` (`Greater Essence of Electricity`) | Cold process | 5 | 318.86 | 330.53 | 0.0% |
| Single `/v1/discover` | Warm miss | 20 | 89.86 | 94.67 | 0.0% |
| Single `/v1/discover` | Warm hit (200) | 20 | 4.87 | 6.76 | 0.0% |
| Single `/v1/discover` | Warm hit (304) | 20 | 5.29 | 7.59 | 0.0% |
| Eight-option batch (`atlas-choice`, 8 groups) | Cold process | 5 | 375.17 | 394.88 | 0.0% |
| Eight-option batch (`atlas-choice`) | Warm miss | 20 | 120.94 | 128.18 | 0.0% |
| Eight-option batch (`atlas-choice`) | Warm hit (200 / 304) | 20 / 20 | 4.98 / 7.75 | 9.54 / 11.39 | 0.0% |
| Dependent 2nd request (`atlas-rewards`, 22 terms, pinned) | Cold process | 5 | 356.68 | 367.18 | 0.0% |
| Dependent 2nd request (`atlas-rewards`) | Warm miss | 20 | 128.04 | 134.47 | 0.0% |
| Dependent 2nd request (`atlas-rewards`) | Warm hit (200 / 304) | 20 / 20 | 4.84 / 5.07 | 7.35 / 11.10 | 0.0% |
| Deep 2-step pair (`atlas-choice` -> pinned `atlas-rewards`) | Warm miss | 15 | 246.40 | 253.69 | 0.0% |
| Deep 2-step pair | Warm hit (200) | 15 | 11.46 | 15.38 | 0.0% |

- **Batching vs. sequential (provisional H5 host timings):** One 8-group `/v1/discover` request ran at `120.23 ms` p50 / `128.16 ms` p95 (n=10) vs. `725.69 ms` p50 / `768.69 ms` p95 for 8 sequential single-option requests (**6.04x faster p50**). Under `c=4` parallel load, 8-option batches ran at `203.70 / 236.04 ms` (`19.04 req/s`, 0% timeouts). Zero timeouts occurred across all 260 requests at `timeout_ms: 4000`.
- **H5 quality and hybrid scoring status:** SQL + lexical discovery (`POST /v1/discover`, `mode: "sql"`) remains the default, and hybrid retrieval is not adopted. Because a further H5 rerun with scoring corrections is underway, these synthetic host runs are **not** cited as H5 quality acceptance or planner routing validation.

## 2. Desktop Resolver Baseline and Loopback Path Benchmark

Reproduced locally on macOS Apple Silicon (debug test binary, isolated paired `1.0.1.2.2` vocabulary root, loopback H4/H5 fixture host):

- **C0 exact-name baseline replay (`replay_contextual_baseline`):** All 11/11 enabled PoE2 `1.0.1.2.2` cases in `contextual.v1.json` matched frozen `baseline_terms` with zero regressions. First sample including cold local vocabulary indexing took **113.76 ms** (`113,763 µs`); the next 10 warm lookups took **0.023–0.074 ms** (`23–74 µs`).
- **C5 desktop loopback path benchmark (`c5_benchmark_loopback_paths`):** Measures desktop resolution, shared `rules_service::search_for_mcp_with_token` (in both Contextual and Legacy modes with a generic question + labels), HTTP transport, observed HTTP status (`200` vs `304`), validation, caching, snapshot pinning, and slow-host timeout enforcement (excludes PostgreSQL query time and LLM inference).

| Path | Provider / entry | Observed cache state | Samples | Grounded | Degraded | Escalations | Timeouts | Lookup p50 (ms) | Lookup p95 (ms) | Target misses (≤300 ms) | Cap violations |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Fast | `desktop_fast` | `warm_miss_200` | 25 | 25 | 0 | 0 | 0 | 0.99 | 2.00 | 0 | 0 |
| Fast | `desktop_fast` | `warm_hit_304` | 25 | 25 | 0 | 0 | 0 | 0.81 | 1.44 | 0 | 0 |
| Fast | `mcp` (`search_for_mcp`) | `warm_miss_200` | 25 | 25 | 0 | 0 | 0 | 0.76 | 0.92 | 0 | 0 |
| Fast | `mcp` (`search_for_mcp`) | `warm_hit_304` | 25 | 25 | 0 | 0 | 0 | 0.58 | 0.74 | 0 | 0 |
| Fast | `mcp_legacy` (`search_for_mcp`) | `legacy_search` (1 req) | 25 | 25 | 0 | 0 | 0 | 0.65 | 0.88 | 0 | 0 |
| Contextual | `desktop_contextual` | `warm_miss_200` (8 opts) | 25 | 25 | 0 | 0 | 0 | 2.50 | 3.91 | — | 0 |
| Contextual | `desktop_contextual` | `warm_hit_304` | 25 | 25 | 0 | 0 | 0 | 1.42 | 1.85 | — | 0 |
| Contextual | `desktop_contextual` | `timeout_degraded` | 5 | **0** | **5** | 0 | 5 | 903.15 | 904.62 | — | 0 |
| Deep | `desktop_deep` | `warm_miss_200` (2 batches) | 25 | 25 | 0 | 25 | 0 | 4.64 | 5.31 | — | 0 |

Simulated slow-host responses (`1,500 ms` server delay against a `900 ms` remaining lookup window preserving the 3 s generation reserve) timed out cleanly at `903.15 / 904.62 ms`, were excluded from `RuleCache`, and recorded **0 grounded successes** and **5 degraded fallbacks**.

## 3. Prior Live Codex Subscription Run (Synthetic Fixtures) and Security/Methodology Audit

### Security and credential audit of prior live run (no new live calls made in this revision)

- **Credential source audit:** Direct read-only metadata inspection confirmed that `~/Library/Application Support/dev.coplayer.desktop/proof-0.2/runtime-home/auth.json` exists with `auth_mode: chatgpt` and `has_api_key: false`. Because the prior `copy_isolated_codex_home` checked the Coplayer path before `$HOME/.codex`, the prior live run (`fe88d60`) used Coplayer's ChatGPT subscription credentials, not global `~/.codex` and not a paid API key.
- **Leftover temporary copy cleanup:** The audit found **1 leftover temporary directory** in `$TMPDIR` containing a copied `codex-home` from an earlier cancelled run (`task-194`, terminated before `TempDir::drop`). That directory was deleted (`0` remaining).
- **Hardening applied in `src-tauri/src/knowledge/eval/bench.rs`:** Removed the global `~/.codex` fallback and removed all credential copying into `$TMPDIR`. `c5_live_codex_comparison` now requires an explicit `COPLAYER_CODEX_HOME` directory (refusing `$HOME/.codex`), verifies the pinned runtime binary SHA-256 against `src-tauri/runtime-manifest.json` via `provider::runtime::verify_runtime_binary`, and requires `account.type == "chatgpt"` via `require_chatgpt_subscription_account` before any turn.

### Recorded observations from the prior live Codex run (`gpt-6.3-astra`, PoE2 `1.0.1.2.2`, synthetic Atlas PNG)

No new live calls were run after the harness hardening. The table below preserves only directly observed metrics from the prior `fe88d60` run (`n=1` per scenario) and **withdraws** previously overstated rubric claims (`0 incorrect claims` / `0 unnecessary questions` were backed only by narrow substring checks on truncated 280-char excerpts, not a full manual claim audit):

| Case | Mode | Observed path | Model calls | Host reqs | Step-1 planning (ms) | First useful (ms) | Complete (ms) | Attached / Verified cited | Citation validity | Grounded classification |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `gem-en` | Legacy | Fast | 1 | 1 | — | 3,679.18 | 8,299.51 | 1 / 1 | 100% | Attached & cited (manual claim audit pending) |
| `atlas-choice` | **Retrieval Off** | Fast | 1 | 0 | — | 4,569.26 | 9,187.81 | 0 / 0 | N/A | Ungrounded conditional |
| `atlas-choice` | **Legacy** | Fast | 1 | 0 | — | 2,393.87 | 6,563.32 | 0 / 0 | N/A | Ungrounded conditional |
| `atlas-choice` | **Contextual** (run 1) | Contextual | 2 | 1 | 3,790.31 | 9,054.46 | 14,196.46 | 8 / 8 | 100% | Attached & cited (manual claim audit pending) |
| `atlas-choice` | **Contextual** (run 2) | Contextual | 2 | 1 | 3,957.28 | 9,321.75 | 14,477.42 | 8 / 8 | 100% | Attached & cited (manual claim audit pending) |
| `atlas-sale` | **Contextual** (history) | Contextual | 2 | 1 | 3,338.20 | 8,999.15 | 12,858.46 | 8 / 8 | 100% | Attached & cited (manual claim audit pending) |
| `atlas-deep` | **Contextual** | Deep (step-2 refinement timed out at 4 s) | 3 | 1 | 3,651.41 (+ ~4,000 timeout) | 10,623.43 | 19,565.80 | 8 / 8 | 100% | **Degraded / incomplete (0 grounded)** — excluded from grounded successes |
| `atlas-slow-host` | **Contextual** | Contextual (lookup timed out) | 2 | 1 | 3,308.04 | 9,498.19 | 14,214.59 | 0 / 0 | N/A | **Degraded / incomplete (0 grounded)** |

- **Prior run caveats (now fixed in `eval/bench.rs` and `eval.rs` for future reruns):**
  1. The prior harness did not record the observed HTTP status (`200` vs `304`) per scenario or time cancelled step-2 refinement via an RAII drop guard (causing the 4 s refinement timeout in `atlas-deep` to leak into `lookup_ms`). Both are now fixed with `PlannerTracker`/`PlannerStepGuard`, explicit decline vs. timeout classification, and `CapturedHostRequest.status`.
  2. `atlas-deep` is reclassified to **degraded / 0 grounded successes** because step-2 refinement timed out before batch 2 could run.
  3. `score_generated_answer` now rejects fabricated/rejected citation IDs (`rejected_count > 0` or `citations_malformed`), requires verified claim support matching cited sources, and detects fabricated percentages, signed roll numbers, and unverified currency price claims.
- **Honest target misses observed on `gpt-6.3-astra`:**
  - **Fast direct lookup (≤ 300 ms p95):** Met on warm H5 host (`94.67 ms` single miss, `6.76–7.59 ms` hit) + desktop loopback (`2.00 ms` warm miss; `113.76 ms` cold local vocab load). Missed on H5 cold server process start (`330.53 ms`, +31 ms over target).
  - **Fast first useful text (≤ 3 s p95):** Missed on `gem-en` (`3,679.18 ms`, n=1).
  - **Contextual first useful text (≤ 5 s p95) and complete (≤ 8 s p95):** Missed across all Contextual turns (`8,999–9,322 ms` first useful, `12,858–14,477 ms` complete) because `gpt-6.3-astra` vision planning alone took `3.34–3.96 s` and final structured generation took ~5 s TTFT / ~10 s total.
  - **Deep complete (≤ 15 s p95):** Missed on `atlas-deep` (`19,565.80 ms`, n=1) with step-2 refinement hitting the `4,000 ms` step timeout.

## 4. Cost Budgets Derived from C0

Because ChatGPT subscription access (`codex app-server`) is flat-rate and rate-limited rather than billed per token, C0 tracks cost via **model dispatches per turn** (`coplayer_inference`) and **host requests per turn** (`coplayer_lookup`):

| Path | Max model dispatches | Cost multiplier vs. C0 baseline | Max host requests | Budget guardrail |
| --- | ---: | ---: | ---: | --- |
| Fast (C0 / C1) | 1 | `1.0x` | 1 (on H1+ host or `Legacy` mode) | Exact local hits bypass planning; zero extra inference cost. See legacy-host 404/405 reconciliation below. |
| Contextual (C2–C4) | 2 | `2.0x` | 1 | Opt-in behind `COPLAYER_POE2_PLANNER=1`; ephemeral 4 s capped JSON planner, 8 options in 1 host batch. |
| Deep (C3–C4) | 3 | `3.0x` | 2 | Single escalation only when linked entities exist, `needs_deep_refinement` holds, and `>= 1,200 ms` remains after reserving 3 s for generation. |

- **OpenCode Go per-token / dollar budget:** **Pending** — no OpenCode Go key is configured in this environment, and paid API usage is excluded.

## 5. Compatibility Matrix, Fast 1-Request Reconciliation, and Rollback Rehearsal

### Runtime rollout, restart-required legacy mode, and Fast 1-request reconciliation

- **Default (env vars unset):** `PoE2RetrievalMode::Discovery` — C1 exact/alias discovery; **contextual planner OFF**. Sends **1** host request on H1–H5 hosts. Against a pre-H1 legacy host returning `404`/`405` on `/v1/discover`, ungrouped requests (`comparison_groups: None` or `Some([])`, including MCP `search_for_mcp`) fall back once to `POST /v1/search` (stripping `comparison_groups` and clamping `limit`/`context_bytes` to legacy bounds), which issues **2** wire HTTP requests on that legacy host.
- **Opt-in pilot:** Start Coplayer with `COPLAYER_POE2_PLANNER=1` (or `COPLAYER_POE2_RETRIEVAL_MODE=contextual`) to enable C2–C4 contextual planning, grouped discovery, and bounded Deep escalation.
- **Restart-required legacy kill-switch (reconciles strict 1-request Fast limit on legacy hosts):** **Restart Coplayer** with `COPLAYER_POE2_RETRIEVAL_MODE=legacy`. This overrides `COPLAYER_POE2_PLANNER=1`, disables both planner and `/v1/discover`, preserves validated MCP labels alongside generic questions, and routes directly to `POST /v1/search` in strictly **1** HTTP request per Fast lookup.

### Rehearsed compatibility and rollback matrix (automated in `src-tauri/src/knowledge/eval.rs`)

| Scenario | Test | Observed result |
| --- | --- | --- |
| Old desktop (`Legacy` `/v1/search`) -> New H4/H5 host | `c5_compatibility_matrix_old_desktop_new_host_and_new_desktop_old_host` | **Pass** — uses isolated `TestVocabRootGuard` vocabulary, executes real HTTP `POST /v1/search` (`1` request, `terms: ["lightning_arrow"]`, HTTP `200`), and parses H4/H5 provenance (`source_label`, `patch`, `limitations`). |
| New desktop (`Discovery` C1) -> Old host (`404` on `/v1/discover`) | `c5_compatibility_matrix_old_desktop_new_host_and_new_desktop_old_host` & `c5_mcp_legacy_mode_preserves_labels_with_generic_question_and_404_fallback_strips_groups` | **Pass** — falls back once to strict `/v1/search` (`2` HTTP requests), strips `comparison_groups`, and clamps `limit`/`context_bytes` to legacy bounds. |
| New desktop (`Legacy` kill-switch) -> Old host | `c5_compatibility_matrix_old_desktop_new_host_and_new_desktop_old_host` & `c5_mcp_legacy_mode_preserves_labels_with_generic_question_and_404_fallback_strips_groups` | **Pass** — strictly `1` HTTP `POST /v1/search` request (reconciling Fast 1-request limit on legacy hosts) and preserves MCP labels even with non-empty generic questions. |
| New desktop (`ContextualPilot` grouped plan) -> Old host (`404` on `/v1/discover`) | `c5_compatibility_matrix_old_desktop_new_host_and_new_desktop_old_host` | **Pass** — returns clean `Unavailable` fallback in `1` request with zero cache pollution. |
| Host snapshot rollback (`12 -> 11`) + live resolver paired `vocabulary.json` swap + real `orchestrate_retrieval` wiring | `c5_rollback_rehearsal_flag_snapshot_and_paired_vocabulary` | **Pass** — real `games::poe2::resolve` reloads swapped v12 -> v11 vocabulary via `TestVocabRootGuard`, pinned snapshot-12 turn gets `409 Conflict`, unpinned turn replaces cache with snapshot 11 (`200` -> `304`), and production `orchestrate_retrieval` runs `0` planner calls in `Discovery`/`Legacy` and `1` in `ContextualPilot`. |
| Auth isolation, runtime SHA-256, subscription-only guard | `c5_auth_and_runtime_guards_reject_global_home_api_key_and_tampered_binary` | **Pass** — rejects missing `COPLAYER_CODEX_HOME`, rejects `$HOME/.codex`, rejects `account.type: "apiKey"`, rejects tampered runtime binary. |
| Cancelled refinement timing, explicit decline vs. timeout, partial exclusion | `c5_refinement_timer_and_decline_vs_timeout_and_partial_exclusion` | **Pass** — RAII timer records cancelled step-2 wall time, distinguishes `escalate: false` from timeout, and excludes `incomplete: true` / timed-out turns from grounded successes. |
| Rubric rejection of fabricated numbers, rejected IDs, unsupported claims | `c5_rubric_rejects_fabricated_numbers_rejected_ids_and_unsupported_claims` | **Pass** — rejects mixed valid+fake IDs, fabricated `%`/`+N`/currency figures, and unrelated replies carrying valid IDs. |
| Negative controls (`0.0.0.0.0`, Victoria 3 isolation, no-image, unreadable) | `c5_negative_controls_zero_incompatible_or_cross_game_evidence` | **Pass** — zero incompatible or cross-game evidence, zero host calls on no-image open question, unreadable plans rejected in Rust. |

## 6. Reproducibility Commands

```sh
# 1. Automated C5 evaluation, compatibility, rollback, auth/rubric, and negative-control suite
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked knowledge::eval::

# 2. C0 exact-name baseline replay (requires Content Host contextual.v1.json and installed 1.0.1.2.2 vocabulary)
COPLAYER_CONTEXTUAL_CASES="../coplayer-content-host/importer/data/eval/contextual.v1.json" \
  cargo test --manifest-path src-tauri/Cargo.toml --lib --locked replay_contextual_baseline -- --ignored --nocapture

# 3. Desktop loopback path latency benchmark (25 samples/bucket incl. search_for_mcp + slow-host timeout)
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked c5_benchmark_loopback_paths -- --ignored --nocapture

# 4. Isolated live Codex subscription A/B/C comparison (requires npm run prepare:runtime + explicit isolated COPLAYER_CODEX_HOME)
COPLAYER_CODEX_HOME="/path/to/isolated/coplayer/runtime-home" \
  cargo test --manifest-path src-tauri/Cargo.toml --lib --locked c5_live_codex_comparison -- --ignored --nocapture
```

## 7. Open Acceptance Items and Gaps

1. **Rerun isolated live Codex comparison under hardened harness + manual claim audit:** The prior `fe88d60` live run has not been rerun under the hardened `COPLAYER_CODEX_HOME` / observed-cache / RAII-timer / stricter-rubric harness (per no-new-live-calls constraint), and full generated replies require manual claim verification before reporting verified incorrect-claim counts.
2. **OpenCode Go live provider evaluation:** Live latency, streaming TTFT, constrained tool-call behavior, and per-token cost budgets remain unmeasured (no OpenCode Go key configured; paid API use excluded).
3. **Multi-sample live provider p50/p95 sweeps:** Prior live Codex run had `n=1` per scenario; `n >= 20` per path/cache state is needed for live p95 distributions.
4. **Real in-game PoE2 screenshot and gameplay acceptance (Milestones B & C):** Native desktop overlay capture with an actual in-game Atlas Skills screenshot and follow-up ("E se eu quiser vender?") remains pending.
5. **Cross-platform and WAN measurements:** Windows and Linux/SteamOS native verification, plus non-loopback WAN TLS RTT against a deployed Content Host, remain pending.
6. **Planner latency vs. target gap:** `gpt-6.3-astra` exceeded proposed Fast first-text (`3.68 s` vs `3 s`), Contextual (`9.0–9.3 s` / `12.9–14.5 s` vs `5 s` / `8 s`), and Deep (`19.6 s` vs `15 s`) targets; resolve via faster planner model selection or target revision before default activation.
7. **H5 scoring rerun and quality acceptance:** `coplayer-content-host` PR #18 (`44a77651`) numbers are provisional host timings only pending the in-progress H5 scoring rerun; do not infer H5 quality acceptance or planner routing validation from those synthetic benchmarks.
8. **Production host deployment:** `coplayer-content-host` deployment (`docs-ai/08-deployment.md`) must precede any default activation.
