# Contextual Retrieval — C5 Pilot Evaluation and Rollback Rehearsal

This report documents Phase 5 (**C5**) evaluation, latency and cost analysis, compatibility checks, and rollback rehearsal for Coplayer's Path of Exile 2 (`poe2`, exact revision `1.0.1.2.2`) contextual retrieval pilot.

**Rollout state:** Contextual planning remains **disabled by default** (`COPLAYER_POE2_PLANNER` unset). No production deployment, default activation, private campaign data, or paid API calls were performed.

## 1. H5 Content Host Reference Measurements (Separate from End-to-End Provider Timings)

Integrated from `coplayer-content-host` PR [#18](https://github.com/luccazii/coplayer-content-host/pull/18) (commit `64f290c4ba6a1211d81e9b50ae0e5b11bef3b1a4`). Measured locally on macOS Apple Silicon against a disposable PostgreSQL 17 + `pgvector 1.0.0` database using the release server binary (`server/target/release/server`) on the full PoE2 `1.0.1.2.2` RePoE snapshot (9,761 approved notes, 19,262 labels, commit `cc38b76790fe8acd7443188a16d52139c8c7eba8`). Host measurements exclude WAN TLS, desktop vocabulary loading, provider vision/text inference, and overlay rendering.

| Host workload (`timeout_ms: 4000`) | Cache / process state | Samples | p50 (ms) | p95 (ms) | Timeout rate |
| --- | --- | ---: | ---: | ---: | ---: |
| Single strict `/v1/search` (`lightning_arrow`) | Cold process | 5 | 244.09 | 256.93 | 0.0% |
| Single strict `/v1/search` | Warm miss | 20 | 32.55 | 35.02 | 0.0% |
| Single strict `/v1/search` | Warm hit (200) | 20 | 4.43 | 8.07 | 0.0% |
| Single `/v1/discover` (`Greater Essence of Electricity`) | Cold process | 5 | 325.84 | 329.22 | 0.0% |
| Single `/v1/discover` | Warm miss | 20 | 88.83 | 95.08 | 0.0% |
| Single `/v1/discover` | Warm hit (200) | 20 | 4.57 | 6.10 | 0.0% |
| Single `/v1/discover` | Warm hit (304) | 20 | 5.98 | 8.42 | 0.0% |
| Eight-option batch (`atlas-choice`, 8 groups) | Cold process | 5 | 359.12 | 363.84 | 0.0% |
| Eight-option batch (`atlas-choice`) | Warm miss | 20 | 121.20 | 126.00 | 0.0% |
| Eight-option batch (`atlas-choice`) | Warm hit (200 / 304) | 20 / 20 | 4.27 / 4.32 | 10.24 / 8.33 | 0.0% |
| Dependent 2nd request (`atlas-rewards`, 22 terms, pinned) | Cold process | 5 | 333.27 | 358.86 | 0.0% |
| Dependent 2nd request (`atlas-rewards`) | Warm miss | 20 | 125.96 | 132.01 | 0.0% |
| Dependent 2nd request (`atlas-rewards`) | Warm hit (200 / 304) | 20 / 20 | 5.32 / 4.53 | 16.65 / 13.46 | 0.0% |
| Deep 2-step pair (`atlas-choice` -> pinned `atlas-rewards`) | Warm miss | 15 | 246.88 | 283.01 | 0.0% |
| Deep 2-step pair | Warm hit (200) | 15 | 11.54 | 14.99 | 0.0% |

- **Batching vs. sequential (H5):** One 8-group `/v1/discover` request ran at `118.99 ms` p50 / `128.53 ms` p95 (n=10) vs. `724.84 ms` p50 / `757.94 ms` p95 for 8 sequential single-option requests (**6.09x faster p50**). Under `c=4` parallel load, 8-option batches ran at `213.67 / 229.06 ms` (`18.60 req/s`, 0% timeouts).
- **Hybrid decision (H5):** SQL + lexical discovery (`POST /v1/discover`, `mode: "sql"`) remains the default. Hybrid retrieval was rejected (zero recall gain over lexical discovery on frozen `contextual.v1.json` [7/7 recall, 7/7 abstentions] and held-out `poe2.pilot_cases.json` [10/10 recall@5, 2/2 abstentions], while adding 1.0–1.5 s cold worker startup, >1.2 GiB RAM, and 850–4,600 ms warm HTTP p95).

## 2. Desktop Resolver Baseline and Loopback Path Benchmark

Reproduced locally on macOS Apple Silicon (debug test binary, loopback fixture host serving H4/H5-compatible PoE2 `1.0.1.2.2` payloads):

- **C0 exact-name baseline replay (`replay_contextual_baseline`):** All 11/11 enabled PoE2 `1.0.1.2.2` cases in `contextual.v1.json` matched frozen `baseline_terms` with zero regressions. First sample including cold local vocabulary indexing took **113.80 ms** (`113,800 µs`); the next 10 warm lookups took **0.023–0.125 ms** (`23–125 µs`).
- **C5 desktop loopback path benchmark (`c5_benchmark_loopback_paths`):** Measures desktop resolution, HTTP transport, validation, caching, snapshot pinning, and slow-host timeout enforcement (excludes PostgreSQL query time and LLM inference).

| Path | Provider / entry | Cache state | Samples | Grounded | Degraded | Escalations | Timeouts | Lookup p50 (ms) | Lookup p95 (ms) | Target misses (≤300 ms) | Cap violations |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Fast | `desktop_fast` | `warm_miss` | 25 | 25 | 0 | 0 | 0 | 0.84 | 1.05 | 0 | 0 |
| Fast | `desktop_fast` | `warm_hit` (304) | 25 | 25 | 0 | 0 | 0 | 0.72 | 0.95 | 0 | 0 |
| Fast | `mcp` | `warm_miss` | 25 | 25 | 0 | 0 | 0 | 0.79 | 1.17 | 0 | 0 |
| Fast | `mcp` | `warm_hit` (304) | 25 | 25 | 0 | 0 | 0 | 0.59 | 0.71 | 0 | 0 |
| Contextual | `desktop_contextual` | `warm_miss` (8 opts) | 25 | 25 | 0 | 0 | 0 | 1.52 | 1.76 | — | 0 |
| Contextual | `desktop_contextual` | `warm_hit` (304) | 25 | 25 | 0 | 0 | 0 | 0.67 | 1.00 | — | 0 |
| Contextual | `desktop_contextual` | `timeout_degraded` | 5 | **0** | **5** | 0 | 5 | 903.31 | 904.06 | — | 0 |
| Deep | `desktop_deep` | `warm_miss` (2 batches) | 25 | 25 | 0 | 25 | 0 | 4.42 | 4.74 | — | 0 |

Simulated slow-host responses (`1,150 ms` server delay against a `900 ms` remaining lookup window preserving the 3 s generation reserve) timed out cleanly at `903.31 / 904.06 ms`, were excluded from `RuleCache`, and recorded **0 grounded successes** and **5 degraded fallbacks**.

## 3. Live Codex Subscription A/B/C Answer Comparison (Synthetic Fixtures)

Executed via `c5_live_codex_comparison` using the verified bundled Codex runtime (`0.180.0`, SHA-256 `80203a1d...`), authorized local ChatGPT subscription (`model: gpt-6.3-astra`), a programmatically generated synthetic Atlas Skills / Essence Dowsing PNG (`920×560`, 8 options with `Electricity` highlighted, zero private screenshots), and the loopback H4/H5 fixture host. Timings are monotonic from turn submission to first alphanumeric streamed answer token (`extract_streaming_reply`, excluding progress messages and planner tokens) and final structured completion.

### Side-by-side comparison (`gpt-6.3-astra`, PoE2 `1.0.1.2.2`, synthetic campaign fixture)

| Case | Mode | Path | Cache state | Model calls | Host reqs | Planning (ms) | Lookup (ms) | First useful (ms) | Complete (ms) | Attached / Verified cited | Citation validity | Incorrect claims | Unnecessary questions | Goal clarification | Gameplay impact |
| --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: | --- |
| `gem-en` | Legacy | Fast | `cold_miss` | 1 | 1 | — | 126.07 | 3,679.18 | 8,299.51 | 1 / 1 | 100% | 0 | 0 | No | `helpful_grounded` |
| `atlas-choice` | **Retrieval Off** | Fast | `bypassed` | 1 | 0 | — | — | 4,569.26 | 9,187.81 | 0 / 0 | N/A | 0 | 0 | Yes | `helpful_conditional` |
| `atlas-choice` | **Legacy** | Fast | `legacy_unmapped` | 1 | 0 | — | — | 2,393.87 | 6,563.32 | 0 / 0 | N/A | 0 | 0 | Yes | `helpful_conditional` |
| `atlas-choice` | **Contextual** | Contextual | `cold_miss` | 2 | 1 | 3,790.31 | 9.98 | 9,054.46 | 14,196.46 | 8 / 8 | 100% | 0 | 0 | Yes | `helpful_grounded` |
| `atlas-choice` | **Contextual** | Contextual | `warm_hit` (304) | 2 | 1 | 3,957.28 | 12.54 | 9,321.75 | 14,477.42 | 8 / 8 | 100% | 0 | 0 | Yes | `helpful_grounded` |
| `atlas-sale` | **Contextual** | Contextual | `warm_miss` (history) | 2 | 1 | 3,338.20 | 2.94 | 8,999.15 | 12,858.46 | 8 / 8 | 100% | 0 | 0 | No (sale stated) | `helpful_grounded` |
| `atlas-deep` | **Contextual** | Deep (step 2 timed out) | `cold_miss` | 3 | 1 | 3,651.41 + 4,000 timeout | 13.97 | 10,623.43 | 19,565.80 | 8 / 8 | 100% | 0 | 0 | Yes | `helpful_grounded` (partial escalation) |
| `atlas-slow-host` | **Contextual** | Contextual | `timeout_degraded` | 2 | 1 | 3,308.04 | 1,698.68 | 9,498.19 | 14,214.59 | 0 / 0 | N/A | 0 | 0 | Yes | `degraded_incomplete` (0 grounded) |

### Key quality and latency findings

1. **Clear grounding improvement over baseline on open questions:** On `atlas-choice` ("Em qual dessas opções devo focar?"), both Retrieval Off and Legacy Lookup attached **0** rules (`legacy_unmapped`) and produced conditional ungrounded answers. Contextual Lookup recognized all 8 Essence Dowsing options from the synthetic PNG in 1 batched `/v1/discover` call, attached **8/8** rules, cited **8/8** verified rule IDs (`note:110`..`note:117`, 100% validity, 0 rejected IDs), avoided assuming a lightning build from the highlighted `Electricity` option, and asked crafting vs. sale value.
2. **Repeated follow-up without re-uploading an image:** On `atlas-sale` ("E se eu quiser vender?"), the planner reused prior turn history (`source: history`), retrieved all 8 options in 1 batch, cited 8/8 verified notes, and declined to rank market prices without dated economy evidence.
3. **Zero regressions on exact-name baseline:** `gem-en` ("Como funciona Lightning Arrow?") resolved via Fast path in 1 model call + 1 host request (`126.07 ms` lookup including initial cold local vocabulary indexing) and cited `note:100` (100% validity).
4. **Honest target misses on live `gpt-6.3-astra` inference latency:**
   - **Fast direct lookup (≤ 300 ms p95):** Met for warm H5 host (`95.08 ms` single miss / `6.10 ms` hit) plus desktop loopback (`1.05 ms` warm miss; `126.07 ms` with cold local vocab load). Missed on H5 cold server process start (`329.22 ms`, +29 ms over budget).
   - **Fast first useful text (≤ 3 s p95):** Missed on `gem-en` (`3,679.18 ms`, n=1; +679 ms over target).
   - **Contextual first useful text (≤ 5 s p95) and complete (≤ 8 s p95):** Missed across all 3 grounded Codex turns (`8,999–9,322 ms` first useful, `12,858–14,477 ms` complete). Vision planning with `gpt-6.3-astra` consumed `3,338–3,957 ms` (just under the 4,000 ms planner cap), and the final structured generation turn added ~5.0–5.6 s TTFT and ~9.5–10.5 s completion. Host latency (`2.9–12.5 ms` fixture; `126.0 ms` H5 warm miss p95) is <2% of end-to-end turn latency.
   - **Deep complete (≤ 15 s p95):** Missed on `atlas-deep` (`19,565.80 ms`, n=1). Step-1 planning (`3,651.41 ms`) succeeded and attached 8 Atlas notes; step-2 refinement hit the `4,000 ms` step timeout before batch 2 could execute, so the final turn answered safely using verified primary evidence (`8/8` citations, 0 fabricated claims, 3 model calls total).
   - **Slow-host degradation:** `atlas-slow-host` timed out at the remaining `1,698.68 ms` lookup budget (preserving the 3 s generation reserve), attached 0 rules, and was classified strictly as `degraded_incomplete` (`grounded_successes = 0`).

## 4. Cost Budgets Derived from C0

Because ChatGPT subscription access (`codex app-server`) is flat-rate and rate-limited rather than billed per token, C0 tracks cost via **model dispatches per turn** (`coplayer_inference`) and **host requests per turn** (`coplayer_lookup`):

| Path | Max model dispatches | Cost multiplier vs. C0 baseline | Max host requests | Budget guardrail |
| --- | ---: | ---: | ---: | --- |
| Fast (C0 / C1) | 1 | `1.0×` | 1 | Exact local hits bypass planning; zero extra inference cost. |
| Contextual (C2–C4) | 2 | `2.0×` | 1 | Opt-in behind `COPLAYER_POE2_PLANNER=1`; ephemeral 4 s capped JSON planner, 8 options in 1 host batch. |
| Deep (C3–C4) | 3 | `3.0×` | 2 | Single escalation only when linked entities exist, `needs_deep_refinement` holds, and `>= 1,200 ms` remains after reserving 3 s for generation. |

- **OpenCode Go per-token / dollar budget:** **Pending** — no OpenCode Go key is configured in this environment, and paid API usage is excluded from this run. Measure live OpenCode Go token counts and p50/p95 latencies before enabling Contextual/Deep on OpenCode Go.
- **Pre-rollout tuning recommendation:** Before activating `COPLAYER_POE2_PLANNER` by default, evaluate a lighter/faster vision model for the compact C2/C3 planner step (target `< 1.5 s` planning) or formally adjust the Codex p95 latency targets (`~10 s` Contextual first useful / `~15 s` complete on `gpt-6.3-astra`).

## 5. Compatibility Matrix and Rollback Rehearsal

### Runtime rollout and kill-switch flags

- **Default (env vars unset):** `PoE2RetrievalMode::Discovery` — C1 exact/alias discovery with automatic 404/405 legacy fallback; **contextual planner OFF**.
- **Opt-in pilot:** `COPLAYER_POE2_PLANNER=1` (or `COPLAYER_POE2_RETRIEVAL_MODE=contextual`) — enables C2–C4 contextual planner, grouped discovery, and bounded Deep escalation.
- **Immediate legacy kill-switch:** `COPLAYER_POE2_RETRIEVAL_MODE=legacy` — overrides `COPLAYER_POE2_PLANNER=1`, disables both planner and `/v1/discover`, and routes strictly to local vocabulary + `POST /v1/search`.

### Rehearsed compatibility and rollback matrix (automated in `src-tauri/src/knowledge/eval.rs`)

| Scenario | Test | Observed result |
| --- | --- | --- |
| Old desktop (`Legacy` `/v1/search`) -> New H4/H5 host | `c5_compatibility_matrix_old_desktop_new_host_and_new_desktop_old_host` | **Pass** — strict `/v1/search` parses H4/H5 extended provenance (`source_label`, `patch`, `limitations`) cleanly with zero errors. |
| New desktop (`Discovery` C1) -> Old host (`404` on `/v1/discover`) | `c5_compatibility_matrix_old_desktop_new_host_and_new_desktop_old_host` | **Pass** — falls back once to strict `/v1/search` (`2` requests total, `trace.cache = "legacy"`). |
| New desktop (`ContextualPilot` grouped plan) -> Old host (`404` on `/v1/discover`) | `c5_compatibility_matrix_old_desktop_new_host_and_new_desktop_old_host` | **Pass** — returns clean `Unavailable` fallback in 1 request with zero cache pollution. |
| Host snapshot rollback (`12 -> 11`) + paired `vocabulary.json` swap | `c5_rollback_rehearsal_flag_snapshot_and_paired_vocabulary` | **Pass** — pinned in-flight turn (`expected_snapshot_id: 12`) gets `409 Conflict` and discards stale state; unpinned turn rejects stale 304, reloads snapshot 11 via HTTP 200, and validates HTTP 304 on snapshot 11. Paired rollback vocabulary loads cleanly. |
| Flag rollback (`Legacy` mode) | `c5_pilot_flag_defaults_off_and_legacy_kill_switch_overrides_planner` & `c5_rollback_rehearsal_flag_snapshot_and_paired_vocabulary` | **Pass** — `0` planner calls, `0` `/v1/discover` requests, overrides `COPLAYER_POE2_PLANNER=1`. |
| Negative controls (`0.0.0.0.0`, Victoria 3 isolation, no-image, unreadable) | `c5_negative_controls_zero_incompatible_or_cross_game_evidence` | **Pass** — zero incompatible or cross-game evidence, zero host calls on no-image open question, unreadable plans rejected in Rust. |

## 6. Reproducibility Commands

```sh
# 1. Automated C5 evaluation, compatibility, rollback, and negative-control suite
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked knowledge::eval::

# 2. C0 exact-name baseline replay (requires Content Host contextual.v1.json and installed 1.0.1.2.2 vocabulary)
COPLAYER_CONTEXTUAL_CASES="../coplayer-content-host/importer/data/eval/contextual.v1.json" \
  cargo test --manifest-path src-tauri/Cargo.toml --lib --locked replay_contextual_baseline -- --ignored --nocapture

# 3. Desktop loopback path latency benchmark (25 samples/bucket + slow-host timeout)
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked c5_benchmark_loopback_paths -- --ignored --nocapture

# 4. Live Codex subscription A/B/C comparison on synthetic fixtures (requires npm run prepare:runtime + local Codex auth)
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked c5_live_codex_comparison -- --ignored --nocapture
```

## 7. Open Acceptance Items and Gaps

The following items remain **open** and are explicitly excluded from completion claims:

1. **OpenCode Go live provider evaluation:** Live latency, streaming TTFT, constrained tool-call behavior, and per-token cost budgets for OpenCode Go (currently verified via synthetic HTTP/SSE tests only; no OpenCode Go API key configured).
2. **Multi-sample live provider p50/p95 sweeps:** Live Codex comparison ran `n=1` per scenario (`8` real turns total); `n >= 20` per path/cache state is needed to confirm live p95 distributions.
3. **Real in-game PoE2 screenshot and gameplay acceptance (Milestones B & C):** Native desktop overlay capture with an actual in-game Atlas Skills screenshot and follow-up ("E se eu quiser vender?") has not yet been executed in this evaluation.
4. **Cross-platform and WAN measurements:** Windows and Linux/SteamOS native verification, plus non-loopback WAN TLS RTT against a deployed Content Host, remain pending.
5. **Planner latency vs. target gap:** `gpt-6.3-astra` exceeded the proposed Fast first-text (`3.68 s` vs `3 s`), Contextual (`9.0–9.3 s` / `12.9–14.5 s` vs `5 s` / `8 s`), and Deep (`19.6 s` vs `15 s`) targets; resolve via faster planner model selection or target revision before default activation.
6. **Production host deployment:** `coplayer-content-host` deployment (`docs-ai/08-deployment.md`) must precede any default activation.
