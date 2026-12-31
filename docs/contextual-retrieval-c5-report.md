# Contextual Retrieval — C5 Pilot Evaluation and Rollback Rehearsal

This report documents Phase 5 (**C5**) evaluation, latency and cost analysis, compatibility checks, and rollback rehearsal for Coplayer's Path of Exile 2 (`poe2`, exact revision `1.0.1.2.2`) contextual retrieval pilot.

**Rollout state:** Contextual planning remains **disabled by default** (`COPLAYER_POE2_PLANNER` unset). Switching between rollout and legacy kill-switch modes (`COPLAYER_POE2_PLANNER`, `COPLAYER_POE2_RETRIEVAL_MODE=legacy`) requires **restarting Coplayer** because environment variables are read by the desktop process without a live UI toggle. No production deployment, default activation, private campaign data, or paid API calls were performed.

## 1. H5 Content Host Reference Measurements (Host-Only; Separate from End-to-End Provider Timings)

Integrated from `coplayer-content-host` PR [#18](https://github.com/luccazii/coplayer-content-host/pull/18) (commit `ad2ddf4c32443abd33807dc0cf59f37a3b40810c`, replacing provisional `44a77651` and superseded `64f290c4`). **Scope: host-only loopback measurements.** No desktop planner routing, vision accuracy, or end-to-end provider acceptance is inferred from these host benchmarks. Measured locally on macOS Apple Silicon against a disposable PostgreSQL 17 + `pgvector 1.0.0` database using the release server binary (`server/target/release/server`) on the full PoE2 `1.0.1.2.2` RePoE snapshot (9,761 approved notes, 19,262 labels, commit `cc38b76790fe8acd7443188a16d52139c8c7eba8`). Host measurements exclude WAN TLS, desktop vocabulary loading, provider vision/text inference, and overlay rendering.

| Host workload (`timeout_ms: 4000`) | Cache / process state | Samples | p50 (ms) | p95 (ms) | Timeout rate |
| --- | --- | ---: | ---: | ---: | ---: |
| Single strict `/v1/search` (`lightning_arrow`) | Cold process | 5 | 254.82 | 264.50 | 0.0% |
| Single strict `/v1/search` | Warm miss | 20 | 33.73 | 37.84 | 0.0% |
| Single strict `/v1/search` | Warm hit (200) | 20 | 3.94 | 6.53 | 0.0% |
| Single `/v1/discover` (`Greater Essence of Electricity`) | Cold process | 5 | 325.78 | 334.94 | 0.0% |
| Single `/v1/discover` | Warm miss | 20 | 90.31 | 96.58 | 0.0% |
| Single `/v1/discover` | Warm hit (200) | 20 | 4.39 | 5.57 | 0.0% |
| Single `/v1/discover` | Warm hit (304) | 20 | 4.37 | 5.15 | 0.0% |
| Eight-option batch (`atlas-choice`, 8 groups) | Cold process | 5 | 368.60 | 391.48 | 0.0% |
| Eight-option batch (`atlas-choice`) | Warm miss | 20 | 124.84 | 135.71 | 0.0% |
| Eight-option batch (`atlas-choice`) | Warm hit (200 / 304) | 20 / 20 | 5.76 / 6.54 | 15.59 / 15.78 | 0.0% |
| Dependent 2nd request (`atlas-rewards`, 22 terms, pinned) | Cold process | 5 | 357.35 | 383.52 | 0.0% |
| Dependent 2nd request (`atlas-rewards`) | Warm miss | 20 | 132.67 | 148.58 | 0.0% |
| Dependent 2nd request (`atlas-rewards`) | Warm hit (200 / 304) | 20 / 20 | 5.81 / 7.39 | 8.88 / 10.59 | 0.0% |
| Deep 2-step pair (`atlas-choice` -> pinned `atlas-rewards`) | Warm miss | 15 | 246.00 | 270.35 | 0.0% |
| Deep 2-step pair | Warm hit (200) | 15 | 9.19 | 15.19 | 0.0% |

- **Batching vs. sequential (host-only):** One 8-group `/v1/discover` request ran at `120.17 ms` p50 / `122.25 ms` p95 (n=10) vs. `716.89 ms` p50 / `727.26 ms` p95 for 8 sequential single-option requests (**5.97x faster p50**). Under `c=4` parallel load, 8-option batches ran at `223.72 / 305.76 ms` (`16.95 req/s`, 0% timeouts). Zero timeouts occurred across all 260 requests at `timeout_ms: 4000`.
- **Host retrieval default:** SQL + lexical discovery (`POST /v1/discover`, `mode: "sql"`) remains the default; hybrid retrieval was not adopted. These host-only numbers do not establish desktop planner accuracy or provider acceptance.

## 2. Desktop Resolver Baseline and Offline Loopback Path Benchmark

Reproduced locally offline on macOS Apple Silicon (debug test binary, isolated paired `1.0.1.2.2` vocabulary root, loopback H4/H5 fixture host, zero live provider calls):

- **C0 exact-name baseline replay (`replay_contextual_baseline`):** All 11/11 enabled PoE2 `1.0.1.2.2` cases in `contextual.v1.json` matched frozen `baseline_terms` with zero regressions. First sample including cold local vocabulary indexing took **112.25 ms** (`112,254 µs`); the next 10 warm lookups took **0.026–0.100 ms** (`26–100 µs`).
- **C5 desktop loopback path benchmark (`c5_benchmark_loopback_paths`):** Measures desktop resolution, shared `rules_service::search_for_mcp_with_token` (in both Contextual and Legacy modes with a generic question + labels), HTTP transport, observed HTTP status (`200` vs `304`), validation, caching, snapshot pinning, and slow-host timeout enforcement (excludes PostgreSQL query time and LLM inference).

| Path | Provider / entry | Observed cache state | Samples | Grounded | Degraded | Escalations | Timeouts | Lookup p50 (ms) | Lookup p95 (ms) | Target misses (≤300 ms) | Cap violations |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Fast | `desktop_fast` | `warm_miss_200` | 25 | 25 | 0 | 0 | 0 | 0.88 | 1.03 | 0 | 0 |
| Fast | `desktop_fast` | `warm_hit_304` | 25 | 25 | 0 | 0 | 0 | 0.75 | 0.96 | 0 | 0 |
| Fast | `mcp` (`search_for_mcp`) | `warm_miss_200` | 25 | 25 | 0 | 0 | 0 | 0.79 | 1.70 | 0 | 0 |
| Fast | `mcp` (`search_for_mcp`) | `warm_hit_304` | 25 | 25 | 0 | 0 | 0 | 0.58 | 0.91 | 0 | 0 |
| Fast | `mcp_legacy` (`search_for_mcp`) | `legacy_search` (1 req) | 25 | 25 | 0 | 0 | 0 | 0.91 | 1.73 | 0 | 0 |
| Contextual | `desktop_contextual` | `warm_miss_200` (8 opts) | 25 | 25 | 0 | 0 | 0 | 1.66 | 2.03 | — | 0 |
| Contextual | `desktop_contextual` | `warm_hit_304` | 25 | 25 | 0 | 0 | 0 | 0.81 | 0.91 | — | 0 |
| Contextual | `desktop_contextual` | `timeout_degraded` | 5 | **0** | **5** | 0 | 5 | 903.19 | 906.17 | — | 0 |
| Deep | `desktop_deep` | `warm_miss_200` (2 batches) | 25 | 25 | 0 | 25 | 0 | 4.74 | 16.97 | — | 0 |

Simulated slow-host responses (`1,500 ms` server delay against a `900 ms` remaining lookup window preserving the 3 s generation reserve) timed out cleanly at `903.19 / 906.17 ms`, were excluded from `RuleCache`, and recorded **0 grounded successes** and **5 degraded fallbacks**.

## 3. Prior Live Codex Run (Synthetic Fixtures) and Security/Methodology Audit

### Security and credential audit of prior live run (offline revision; zero new live calls)

- **Historical credential source unproven:** The exact credential source used by the prior `fe88d60` live run is **unproven**. In `fe88d60`, `copy_isolated_codex_home` checked `COPLAYER_CODEX_AUTH_FILE` with higher precedence than `dev.coplayer.desktop/proof-0.2/runtime-home/auth.json` without logging which branch was taken, and did not verify `account.type == "chatgpt"` on `account/read`. Post-hoc read-only metadata inspection only shows that `dev.coplayer.desktop/proof-0.2/runtime-home/auth.json` currently exists on disk (`auth_mode: chatgpt`, `has_api_key: false`); it does not prove what `fe88d60` read. Accordingly, `fe88d60` live rows are preserved only as historical diagnostic observations and **not** as acceptance evidence.
- **Leftover temporary copy cleanup:** The audit found **1 leftover temporary directory** in `$TMPDIR` containing a copied `codex-home` from an earlier cancelled run (`task-194`, terminated before `TempDir::drop`). That directory was deleted (`0` remaining).
- **Hardening applied in `src-tauri/src/knowledge/eval/bench.rs`:**
  - Removed all credential copying into `$TMPDIR` and removed global `~/.codex` fallback.
  - `resolve_isolated_codex_home` fails closed on missing `COPLAYER_CODEX_HOME`, missing `HOME`, symlinks (on `runtime-home`, parent `proof-0.2`, `auth.json`, or `config.toml`), hardlinked files (`nlink != 1` or matching `~/.codex/auth.json` inode), global `~/.codex` or `$HOME` overlap, permissive directory modes (`mode & 0o077 != 0`), non-managed paths (requires exclusive `.../proof-0.2/runtime-home`), `OPENAI_API_KEY` presence, non-`chatgpt` `auth_mode`, or any mismatch against production `src-tauri/src/provider/runtime.toml`.
  - Enforces production pinned runtime binary SHA-256 (`provider::runtime::verify_runtime_binary`), installs paired synthetic fixture vocabulary via `TestVocabRootGuard` (never reading host user vocabulary), refreshes and verifies ChatGPT subscription (`account/read` with `refreshToken: true` + `provider::protocol::is_chatgpt_account`) before **every** analysis turn, enforces production `protocol.rs` completion (`LiveTurnAccumulator`: requires non-commentary `item/completed` `agentMessage` + `turn/completed` with `status == "completed"`, rejecting deltas-only, failed/interrupted turns, and `coplayer/toolRejected`), and retains full synthetic answers for manual claim audit only in the private gitignored `.local/c5-audit/` directory (`0o700`/`0o600`, rejecting symlinks).

### Historical diagnostic observations from `fe88d60` (`gpt-6.3-astra`, unproven credential provenance, `n=1` per scenario)

No new live calls were run after harness hardening. Unverified claim-count assertions from earlier drafts remain withdrawn, and `atlas-deep` is classified as degraded (`0` grounded):

| Case | Mode | Observed path | Model calls | Host reqs | Step-1 planning (ms) | First useful (ms) | Complete (ms) | Attached / Verified cited | Citation validity | Classification |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `gem-en` | Legacy | Fast | 1 | 1 | — | 3,679.18 | 8,299.51 | 1 / 1 | 100% | Diagnostic only (unproven auth + manual audit pending) |
| `atlas-choice` | **Retrieval Off** | Fast | 1 | 0 | — | 4,569.26 | 9,187.81 | 0 / 0 | N/A | Ungrounded conditional |
| `atlas-choice` | **Legacy** | Fast | 1 | 0 | — | 2,393.87 | 6,563.32 | 0 / 0 | N/A | Ungrounded conditional |
| `atlas-choice` | **Contextual** (run 1) | Contextual | 2 | 1 | 3,790.31 | 9,054.46 | 14,196.46 | 8 / 8 | 100% | Diagnostic only (unproven auth + manual audit pending) |
| `atlas-choice` | **Contextual** (run 2) | Contextual | 2 | 1 | 3,957.28 | 9,321.75 | 14,477.42 | 8 / 8 | 100% | Diagnostic only (unproven auth + manual audit pending) |
| `atlas-sale` | **Contextual** (history) | Contextual | 2 | 1 | 3,338.20 | 8,999.15 | 12,858.46 | 8 / 8 | 100% | Diagnostic only (unproven auth + manual audit pending) |
| `atlas-deep` | **Contextual** | Deep (step-2 refinement timed out at 4 s) | 3 | 1 | 3,651.41 (+ ~4,000 timeout) | 10,623.43 | 19,565.80 | 8 / 8 | 100% | **Degraded / incomplete (0 grounded)** |
| `atlas-slow-host` | **Contextual** | Contextual (lookup timed out) | 2 | 1 | 3,308.04 | 9,498.19 | 14,214.59 | 0 / 0 | N/A | **Degraded / incomplete (0 grounded)** |

- **Latency target misses observed in prior diagnostic run (`gpt-6.3-astra`):**
  - **Fast direct lookup (≤ 300 ms p95):** Met on warm H5 host (`96.58 ms` single miss, `5.15–5.57 ms` hit) + desktop loopback (`1.03 ms` warm miss; `112.25 ms` cold local vocab load). Missed on H5 cold server process start (`334.94 ms`, +35 ms over target).
  - **Fast first useful text (≤ 3 s p95):** Missed on `gem-en` (`3,679.18 ms`, n=1).
  - **Contextual first useful text (≤ 5 s p95) and complete (≤ 8 s p95):** Missed (`8,999–9,322 ms` first useful, `12,858–14,477 ms` complete; vision planning alone took `3.34–3.96 s`).
  - **Deep complete (≤ 15 s p95):** Missed on `atlas-deep` (`19,565.80 ms`, n=1) after step-2 refinement hit the `4,000 ms` step timeout.

## 4. Cost Budgets Derived from C0

Because ChatGPT subscription access (`codex app-server`) is flat-rate and rate-limited rather than billed per token, C0 tracks cost via **model dispatches per turn** (`coplayer_inference`) and **host requests per turn** (`coplayer_lookup`):

| Path | Max model dispatches | Cost multiplier vs. C0 baseline | Max host requests | Budget guardrail |
| --- | ---: | ---: | ---: | --- |
| Fast (C0 / C1) | 1 | `1.0x` | 1 | Enforced as an actual HTTP request cap inside `rules_service::execute_batch` (even on legacy 404/405 hosts). |
| Contextual (C2–C4) | 2 | `2.0x` | 1 | Opt-in behind `COPLAYER_POE2_PLANNER=1`; actual HTTP cap of 1 enforced even for ungrouped plans (`groups: []`). |
| Deep (C3–C4) | 3 | `3.0x` | 2 | Single escalation only when linked entities exist, `needs_deep_refinement` holds, `< 2` HTTP requests used, and `>= 1,200 ms` remains after reserving 3 s for generation. |

- **OpenCode Go per-token / dollar budget:** **Pending** — no OpenCode Go key is configured in this environment, and paid API usage is excluded.

## 5. Compatibility Matrix, HTTP Cap Reconciliation, and Rollback Rehearsal

### Runtime rollout, actual HTTP caps, and restart-required legacy mode

- **Default (env vars unset):** `PoE2RetrievalMode::Discovery` — C1 exact/alias discovery; **contextual planner OFF**. Inside desktop turn orchestration (`rules_service::execute_batch`), `TurnRulesBudget` passes the remaining wire HTTP request cap (`1` for Fast, `1` for Contextual including ungrouped plans, `2` for Deep) into `client::run_lookup_with_http_cap`. On a legacy `404`/`405` host, a Fast or Contextual desktop turn therefore never violates its 1-request cap; it returns a clean `Unavailable` fallback instructing the operator to disable `COPLAYER_POE2_PLANNER` or restart with `COPLAYER_POE2_RETRIEVAL_MODE=legacy`.
- **Standalone / MCP ungrouped legacy fallback (`client::run_lookup`, `rules_service::search_for_mcp`):** When `max_http_requests` is unbounded (external MCP callers), an ungrouped `404`/`405` fallback retries once on `POST /v1/search`, strips `comparison_groups`, and enforces legacy `MAX_EVIDENCE_ITEMS` (5) and `MAX_EVIDENCE_BYTES` (6144) on **both** the outbound request and inbound response filtering (`validate_and_filter_response`).
- **Opt-in pilot:** Start Coplayer with `COPLAYER_POE2_PLANNER=1` (or `COPLAYER_POE2_RETRIEVAL_MODE=contextual`) to enable C2–C4 contextual planning, grouped discovery, and bounded Deep escalation.
- **Restart-required legacy kill-switch:** **Restart Coplayer** with `COPLAYER_POE2_RETRIEVAL_MODE=legacy`. Overrides `COPLAYER_POE2_PLANNER=1`, disables planner and `/v1/discover`, preserves validated MCP labels alongside non-empty generic questions, and routes directly to `POST /v1/search` in strictly **1** HTTP request per Fast lookup.

### Rehearsed compatibility, security, rubric, and rollback matrix (`src-tauri/src/knowledge/eval.rs`)

| Scenario | Test | Observed result |
| --- | --- | --- |
| Old desktop (`Legacy` `/v1/search`) -> New H4/H5 host | `c5_compatibility_matrix_old_desktop_new_host_and_new_desktop_old_host` | **Pass** — uses isolated `TestVocabRootGuard`, sends real HTTP `POST /v1/search` (`1` request, `terms: ["lightning_arrow"]`, HTTP `200`), and parses H4/H5 provenance (`source_label`, `patch`, `limitations`). |
| New desktop (`execute_batch` Fast & Contextual ungrouped `groups: []`) -> Old host (`404`) | `c5_rules_service_enforces_http_caps_and_legacy_inbound_bounds` | **Pass** — enforces strict `1` actual HTTP request cap (no 2nd `/v1/search` retry violating turn budget). |
| MCP `search_for_mcp` 6 approved Atlas labels -> Limit-ignoring old host (`404` -> `/v1/search`) | `c5_rules_service_enforces_http_caps_and_legacy_inbound_bounds` | **Pass** — strips `comparison_groups`, clamps outbound request AND inbound response filtering to `<= 5` items (`MAX_EVIDENCE_ITEMS`) and `<= 6144` bytes (`MAX_EVIDENCE_BYTES`) even when the legacy host ignores `limit` and returns 6 padded notes. |
| New desktop (`Legacy` kill-switch) -> Old host (incl. MCP generic question + labels) | `c5_compatibility_matrix_old_desktop_new_host_and_new_desktop_old_host` & `c5_mcp_legacy_mode_preserves_labels_with_generic_question_and_404_fallback_strips_groups` | **Pass** — strictly `1` HTTP `POST /v1/search` request and preserves validated MCP labels alongside non-empty generic questions. |
| Host snapshot rollback (`12 -> 11`) + live resolver paired `vocabulary.json` swap + real `orchestrate_retrieval` wiring | `c5_rollback_rehearsal_flag_snapshot_and_paired_vocabulary` | **Pass** — real `games::poe2::resolve` reloads swapped v12 -> v11 vocabulary via `TestVocabRootGuard`, pinned snapshot-12 turn gets `409 Conflict`, unpinned turn replaces cache with snapshot 11 (`200` -> `304`), and production `orchestrate_retrieval` runs `0` planner calls in `Discovery`/`Legacy` and `1` in `ContextualPilot`. |
| Exclusive managed home, symlinks, hardlinks, missing `HOME`, config mismatch, API key, tampered runtime | `c5_auth_and_runtime_guards_reject_global_home_api_key_and_tampered_binary` | **Pass** — fails closed on every adversarial auth, symlink/hardlink, permission, config, and runtime-hash check. |
| Production `protocol.rs` turn completion & private `.local/c5-audit/` bundle | `c5_live_turn_protocol_enforces_final_item_and_private_audit_bundle` | **Pass** — rejects deltas-only, `failed`/`interrupted`, commentary-only, and `coplayer/toolRejected`; writes full synthetic answers only into private `.local/c5-audit/` (`0o600`) and rejects symlinked `.local`. |
| Primary timeouts, failed step-2 with retained primary degraded, `404/200` retry not Deep | `c5_refinement_timer_and_decline_vs_timeout_and_partial_exclusion` | **Pass** — counts primary step-1 timeouts, marks failed step-2 with retained primary degraded, classifies `404/200` retry as Fast `legacy_fallback` (not Deep), distinguishes explicit decline, and excludes partial `incomplete: true` evidence from grounded. |
| Exact numeric token & claim support + manual audit deferral | `c5_rubric_rejects_fabricated_numbers_rejected_ids_and_unsupported_claims` | **Pass** — rejects `"Electricity concede 50% de dano"` (`fabricated_percent:50%` + `unsupported_damage_claim`) and `"Electricity concede 150% de dano"` against `note:116` (`150%`), rejects `+80` against `+180` and mixed fake IDs, and defers uncertain extra claims to `ClaimAuditStatus::NeedsManualAudit` (`supported_recommendations = false`). |
| Negative controls (`0.0.0.0.0`, Victoria 3 isolation, no-image, unreadable) | `c5_negative_controls_zero_incompatible_or_cross_game_evidence` | **Pass** — zero incompatible or cross-game evidence, zero host calls on no-image open question, unreadable plans rejected in Rust. |

## 6. Reproducibility Commands (Offline)

```sh
# 1. Automated C5 evaluation, compatibility, rollback, auth/protocol/rubric, and HTTP-cap suite
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked knowledge::eval::

# 2. C0 exact-name baseline replay (requires Content Host contextual.v1.json and installed 1.0.1.2.2 vocabulary)
COPLAYER_CONTEXTUAL_CASES="../coplayer-content-host/importer/data/eval/contextual.v1.json" \
  cargo test --manifest-path src-tauri/Cargo.toml --lib --locked replay_contextual_baseline -- --ignored --nocapture

# 3. Desktop loopback path latency benchmark (25 samples/bucket incl. search_for_mcp + slow-host timeout)
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked c5_benchmark_loopback_paths -- --ignored --nocapture

# 4. Future authorized live Codex run (requires npm run prepare:runtime + exclusive proof-0.2/runtime-home)
COPLAYER_CODEX_HOME="/path/to/app-data/proof-0.2/runtime-home" \
  cargo test --manifest-path src-tauri/Cargo.toml --lib --locked c5_live_codex_comparison -- --ignored --nocapture
```

## 7. Open Acceptance Items and Gaps

1. **Fresh authorized live Codex rerun under hardened harness + manual full-reply claim audit:** Prior `fe88d60` live observations have unproven credential provenance (`COPLAYER_CODEX_AUTH_FILE` precedence) and un-audited free-form claims; a fresh live rerun under the hardened `COPLAYER_CODEX_HOME` / `LiveTurnAccumulator` / `.local/c5-audit/` harness plus manual claim audit is required before acceptance.
2. **OpenCode Go live provider evaluation:** Live latency, streaming TTFT, constrained tool-call behavior, and per-token cost budgets remain unmeasured (no OpenCode Go key configured; paid API use excluded).
3. **Multi-sample live provider p50/p95 sweeps:** `n >= 20` per path/cache state is needed for live provider p95 distributions.
4. **Real in-game PoE2 screenshot and gameplay acceptance (Milestones B & C):** Native desktop overlay capture with an actual in-game Atlas Skills screenshot and follow-up ("E se eu quiser vender?") remains pending.
5. **Cross-platform and WAN measurements:** Windows and Linux/SteamOS native verification, plus non-loopback WAN TLS RTT against a deployed Content Host, remain pending.
6. **Planner latency vs. target gap:** Prior diagnostic `gpt-6.3-astra` turns exceeded proposed Fast first-text (`3.68 s` vs `3 s`), Contextual (`9.0–9.3 s` / `12.9–14.5 s` vs `5 s` / `8 s`), and Deep (`19.6 s` vs `15 s`) targets; resolve via faster planner model selection or target revision before default activation.
7. **Production host deployment:** `coplayer-content-host` deployment (`docs-ai/08-deployment.md`) must precede any default activation.
