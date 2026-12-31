# Contextual retrieval — Coplayer

[Coordination and acceptance](https://github.com/luccazii/coplayer-content-host/blob/HEAD/docs-ai/09-contextual-retrieval.md) · [Content Host](https://github.com/luccazii/coplayer-content-host/blob/HEAD/docs-ai/09-content-host.md)

Status — C0 diagnostics, C1 discovery, C2 planning, C3 bounded retrieval orchestration, C4 verified citations with PT-BR sources UI, and C5 evaluation harness, live Codex synthetic A/B/C comparison, and rollback rehearsal implemented and verified locally. Contextual planning remains disabled by default (`COPLAYER_POE2_PLANNER` unset). OpenCode Go live benchmarks, multi-sample native p50/p95 sweeps, live in-game screenshot acceptance (Milestones B–C), and production deployment remain pending. C denotes Coplayer and H denotes Content Host. Contract dependencies allow work against agreed fixtures before implementation is complete. Record evidence next to each completed task.

Keep campaign state local. Use the submitted screenshot and the question “Em qual dessas opções devo focar?” as the Atlas pilot. Complete milestone A before live integration in C3 and milestone B before accepting C4. Enable the pilot only after the compatible H5 release.

## Desktop routing and targets

| Path | Selection and execution | Max model calls | Max host requests | Proposed p95 |
| --- | --- | ---: | ---: | --- |
| Fast | Text or confirmed context identifies the subject. Retrieve directly, then answer. | 1 | 1 | Direct lookup ≤ 300 ms, first useful text ≤ 3 s |
| Contextual | Resolve a visual or conversational reference with a compact plan, fetch all options together, then answer. | 2 | 1 | First useful text ≤ 5 s, complete ≤ 8 s |
| Deep | A comparison needs evidence that depends on the first result. Plan, retrieve, refine once, retrieve and answer. | 3 | 2 | Complete ≤ 15 s |

These limits apply to the full turn, including tool continuations. Measure from submission to rendered text and completion. The direct lookup includes local resolution, network and validation. External MCP callers control their own inference.

## C0

**Trace current lookups**

Requires — None

Deliverable — Lookup baseline for each entry point

- [ ] Trace the path from `storage/messages.rs` through `knowledge/games/poe2.rs`, `knowledge/client.rs` and `provider/analysis.rs`. Cover OpenCode and MCP `search_game_rules`. Distinguish disabled, missing vocabulary, unmapped, ambiguous, request sent, timeout, authorization failure, incompatible version, empty result and attached evidence. Track cited evidence separately. Record counts, timing and reason codes without raw text or images.
- [ ] Use a monotonic clock for submission, planning, lookup, first useful text rendered and completion. Record initial and final path, call counts, cache outcome and timeout stage. Measure the existing flow first.

### Baseline and replay

- [x] Both desktop adapters use the immutable player text from `storage/messages.rs` through `provider/analysis.rs`. OpenCode calls the shared retrieval helper from `provider/opencode/client.rs`. The MCP `search_game_rules` handler passes its own question directly into the same client. The legacy resolver does not read the capture. Exact matches may trigger a search. Unmapped terms, ambiguous labels or missing vocabulary stop before HTTP.
- [x] Run with `COPLAYER_TRACE_LOOKUPS=1` to collect local stderr counters for `chatgpt`, `opencode_go` and `mcp`. Each `coplayer_lookup` line includes monotonic microseconds from entry to validation or interruption, primary result, term count, attempted searches including OAuth retries, wiki attempts and attached evidence. The legacy path has no model planning or evidence cache. Vocabulary loading can be warm independently. `Timeout` refers to the search stage. `coplayer_inference` counts desktop model dispatch attempts, excluding the external MCP client. No request text, images, IDs, URLs, credentials or evidence are emitted.
- [x] Both overlay views measure submission to first alphanumeric answer text and completed animated answer after Vue DOM updates. Read `coplayer.firstAnswer` and `coplayer.completeAnswer` through a local PerformanceObserver. Only the latest sample of each type is retained. Progress and reasoning are excluded. This measures DOM updates, not physical display or semantic usefulness. The synthetic overlay test uses a controlled clock and switches views mid-answer.
- [x] Replay the shared cases by setting `COPLAYER_CONTEXTUAL_CASES` to the absolute path of `importer/data/eval/contextual.v1.json` in Content Host. Run `cargo test --manifest-path src-tauri/Cargo.toml --lib --locked replay_contextual_baseline -- --ignored --nocapture`. The test checks the installed alias digest before sampling. On macOS in the debug profile, all 11 enabled PoE2 cases for 1.0.1.2.2 matched the frozen terms. The first local resolution took 116,440 µs including vocabulary indexing. The next ten took 20–82 µs. This single run excludes HTTP, model generation, UI and image interpretation. It cannot establish a p95 target.
- [ ] Measure real native submissions for each provider and MCP separately. The current structured answer schema has no knowledge citation field. Record `cited=unknown` until C4 validates explicit rule IDs. Attached evidence counts cannot establish usage. Keep the phase open for live acceptance.

## C1

**Implement the discovery client**

Requires — [C0](#c0), [H1](https://github.com/luccazii/coplayer-content-host/blob/HEAD/docs-ai/09-content-host.md#h1) (contract)

Deliverable — Client passing shared fixtures

- [x] Add typed discovery requests and responses in `knowledge/client.rs`. Keep exact local hits fast. Distinguish ambiguous labels from missing vocabulary. Validate scope and snapshot on every response, deduplicate IDs and handle a legacy host through strict search. A missing local alias may trigger discovery only for validated game labels or approved topics.
- [x] Cache validated rules locally by campaign, game, patch, snapshot, mode, DLCs, conditions, query and authorization scope. Reuse only with a current snapshot identity. Revalidate stale entries and clear on logout or scope changes. Keep player observations separate from rules.

### C1 delivery and replay

The desktop chat and MCP rules tool share the PoE2 resolver. Direct exact hits outside the approved discovery vocabulary keep the strict endpoint. Approved Atlas and essence topics, selector labels and 22 reward names can use `POST /v1/discover` even with stale local vocabulary. The client sends validated game terms only. Unknown questions without a safe label stay local. The generic screenshot-only prompt still requires C2.

The client checks ordered term results, candidate counts, match types, distinct keys, evidence scope, positive snapshot identity and any pinned snapshot. It deduplicates evidence IDs within each category. A 404 or 405 allows one fallback to strict search. Conflicts, authorization failures, invalid data and timeouts do not trigger that fallback. Conditions stay unconfirmed.

Only successful discovery evidence enters the bounded, in-memory cache. The active scope includes the campaign, host, credential fingerprint, game, release, DLCs, mode, conditions and locale. A query includes its limits, terms and optional snapshot pin. Each reuse requires an authorized 304 for the known snapshot. A new 200 replaces the old result after validation. Credential, settings or scope changes invalidate the cache. Only cache status is added to the optional C0 trace.

Automated checks passed in the desktop repository with `npm run build`, `npm run check:rust` and `npm run test:rust` (189 passed, six opt-in tests skipped). Tests cover label filtering, mixed terms, wrong game or patch, pinned snapshot conflicts, stale replies, duplicate IDs and legacy support. The disposable H1 host returned one recognized and one unknown label in the same request and revalidated the evidence over HTTP 304. Use the [shared plan](https://github.com/luccazii/coplayer-content-host/blob/HEAD/docs-ai/09-contextual-retrieval.md) for the benchmark results and integration setup. With the disposable host configuration supplied by the harness, run the following command.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked replay_discovery_host -- --ignored --nocapture
```

The test reads `COPLAYER_DISCOVERY_URL`, `COPLAYER_DISCOVERY_TOKEN`, `COPLAYER_DISCOVERY_VERSION` and the test vocabulary under `COPLAYER_POE2_DIR`. It also measures 20 pairs of uncached and revalidated requests from PT-BR input to validated evidence. The harness isolates the import and never activates it in the user's database.

## C2

**Plan from submitted context**

Requires — [C1](#c1), [H2](https://github.com/luccazii/coplayer-content-host/blob/HEAD/docs-ai/09-content-host.md#h2) (contract)

Deliverable — Validated plans for open questions

- [x] Route explicit, unambiguous questions directly to existing retrieval. For an open decision or unresolved reference, use the configured image-capable provider with the already submitted context to produce a structured plan containing intent, screen, candidate labels, source references, comparison groups and missing inputs. Use relevant same-chat history for follow-ups and distinguish historical observations from current ones. Prefer the current capture. Preserve text-only operation when vision is unavailable.
- [x] Validate the plan in Rust. The application owns game, patch, DLCs, credentials and endpoints. Allow only bounded game concepts from the approved vocabulary or validated game UI fields. Reject arbitrary text, embedded instructions, personal identifiers and unsupported conditions. Never forward screenshots, raw prompts, chat history, campaign state or build details to the host. If no safe concept survives, ask for the missing context or answer from visible evidence.
- [x] Select fast locally when the subject is clear. Reuse confirmed same-chat context unless superseded by a new capture. Otherwise request a compact structured plan without prose. Group the eight Atlas options together. Skip planning when retrieval is disabled.

For isolated testing, set `COPLAYER_POE2_PLANNER=1` before starting the desktop with knowledge enabled and a compatible PoE2 patch and host. Leave it unset for normal use until H5. The pilot covers Atlas and Essences. A direct named lookup skips inference. A new image overrides history. A text follow-up can reuse the last exchange from this chat with matching version and DLCs. Without a relevant source the existing text route remains available.

The [planner](../src-tauri/src/provider/planning.rs) uses a private Codex turn or the configured OpenCode transport. It waits up to four seconds for a plan. [Rust validation](../src-tauri/src/knowledge/planner.rs) maps IDs to reviewed names and checks group indices before sending the H2 request. Timeout or invalid output leaves text retrieval available. The shared deadline belongs to C3. Use `COPLAYER_TRACE_LOOKUPS=1` to inspect routing and planning time.

Synthetic provider tests exercise Codex event isolation and four OpenCode protocols. The isolated HTTP replay checks the 33-topic catalog against H2 and attaches eight Atlas notes from a synthetic selection, then revalidates via 304. Live screenshot recognition and response latency remain unmeasured.

## C3

**Run bounded tool calls**

Requires — [C2](#c2), [H3](https://github.com/luccazii/coplayer-content-host/blob/HEAD/docs-ai/09-content-host.md#h3)

Deliverable — One answer per turn with bounded lookups

- [x] Extract one read-only rules service for desktop chat and MCP. Reuse `search_game_rules` semantics. Implement a provider adapter for constrained tool calls where supported and a structured plan → Rust lookup → answer path otherwise. Verify capabilities separately for Codex and OpenCode. Keep general tools disabled. External MCP clients supply their own question or extracted labels and decide when to invoke the tool.
- [x] For grounded choice requests with usable candidates, run the lookup before final generation. Only the deep path permits a second batch for missing effects or linked entities. For example, discover the Atlas choice first, then retrieve the associated essence effects. Cap at two batches per turn, bound evidence size, stop repeated queries and share a deadline. Respect cancellation, chat identity, provider changes and disabled settings throughout. Deliver a single final response on timeout or partial success.
- [x] Enforce the table limits in Rust. Batch independent terms in one request. Escalate contextual to deep only for a specific unresolved rule that could change the answer. Carry forward elapsed time and calls. Reserve generation time using C0 measurements, cancel slow lookups and answer with available evidence. Skip optional work when the remaining budget is insufficient.

The shared read-only [rules service](../src-tauri/src/knowledge/rules_service.rs) backs both desktop chat orchestration ([planning.rs](../src-tauri/src/provider/planning.rs)) and MCP `search_game_rules` (which accepts `question` and/or validated `labels` while keeping general tools disabled). Provider capabilities are verified separately: Codex (`ActiveProviderKind::Chatgpt`) uses `RetrievalAdapterMode::StructuredPlan` on ephemeral read-only threads with runtime tools rejected, while OpenCode Go (`ActiveProviderKind::OpencodeGo`) uses `RetrievalAdapterMode::ConstrainedToolCall` declaring only `search_game_rules` across Chat Completions, Anthropic, Responses, and Google protocols with HTTP 422 fallback to structured JSON. `TurnRulesBudget` enforces Fast (1 model / 1 host), Contextual (2 model / 1 host), and Deep (3 model / 2 host) caps, duplicate query suppression, snapshot pinning across batches, shared deadlines with 3 s reserved generation time, and cancellation. `ApprovedEvidence::merge_secondary` bounds combined Deep evidence while preserving primary items, and incomplete H3 responses keep partial verified evidence without entering `RuleCache`.

Automated verification passed with `npm run check:rust`, `npm run test:rust` (212 passed, 6 opt-in tests ignored), `npm run lint`, `npm run check:frontend`, and `npm run build`. Synthetic tests cover all four OpenCode tool protocols, HTTP 422 fallback, Deep escalation with snapshot pinning, cancellation mid-planning, slow-host timeouts, duplicate suppression, and MCP `search_game_rules` labels. Live native provider replay and latency measurements remain open for Milestone B acceptance.

## C4

**Explain recommendations**

Requires — [C3](#c3), [H4](https://github.com/luccazii/coplayer-content-host/blob/HEAD/docs-ai/09-content-host.md#h4) (contract)

Deliverable — Verified citations and PT-BR status

- [x] Combine approved rules with local campaign goals, build and current observations. Compare only supported alternatives, explain trade-offs, and distinguish observed text, sourced facts and inference. Avoid market rankings without dated economy evidence. For missing goals, ask whether the player wants crafting materials or sale value when that distinction changes the answer.
- [x] Show PT-BR status and expandable sources per message. Distinguish “Base consultada, sem resultados”, “Base indisponível” and “Resposta com fontes”. Verify cited IDs against attached evidence. Record retrieval and citation independently. Never infer model use solely from attachment.
- [x] Stream final answer text as soon as supported, preserving structured output validation. Buffer incomplete citations and never expose raw JSON or planner output. If streaming is unavailable, record the first actual rendered answer. Progress indicators do not qualify.

Structured citation verification lives in [citations.rs](../src-tauri/src/knowledge/citations.rs), backed by canonical `fact:N`, `note:N`, `notice:N`, and `wiki:N` IDs with H4 provenance fields (`patch`, `source_label`, `limitations`, and per-group `missing_reason`) parsed in [client.rs](../src-tauri/src/knowledge/client.rs) and [discovery.rs](../src-tauri/src/knowledge/client/discovery.rs). Both Codex and OpenCode adapters validate cited IDs against attached evidence on completion, keep `retrieval_outcome` and `citation_status` independent via SQLite migration v19 ([citations.sql](../src-tauri/src/storage/citations.sql)), and clear pending citation state on cancel or failure. [structured.rs](../src-tauri/src/provider/structured.rs) declares `citations` in the structured schema, buffers incomplete inline citation tags monotonically during streaming, strips inline tags from the final persisted reply, and never exposes raw JSON or planner output. [poe2.rs](../src-tauri/src/game/poe2.rs) enforces grounded comparison rules (no market rankings without dated economy evidence, and asking crafting materials vs. sale value when missing). The overlay renders PT-BR status labels (`"Base consultada, sem resultados"`, `"Base indisponível"`, and `"Resposta com fontes"`) and expandable per-message sources in [KnowledgeSourcesDisclosure.vue](../src/components/overlay/KnowledgeSourcesDisclosure.vue), never inferring model use from attachment alone.

Automated verification passed with `npm run check:rust`, `npm run test:rust` (217 passed, 0 failed, 6 ignored), `npm run lint`, `npm run check:frontend`, `npm run test:overlay` (80 passed, 0 failed), and `npm run build`. Tests cover citation verification and fabricated-ID rejection, monotonic stream buffering and malformed citations, v18-to-v19 and v19 independent persistence/fork copying, PT-BR sources disclosure states, and buffered completion timing excluding progress labels. Live native provider verification, real screenshot latency benchmarks, and C5/H5 evaluation remain open for Milestone B acceptance.

## C5

**Evaluate answers and roll out**

Requires — [C4](#c4), [H5](https://github.com/luccazii/coplayer-content-host/blob/HEAD/docs-ai/09-content-host.md#h5) (contract)

Deliverable — Pilot report and rollback rehearsal

- [ ] Compare generated answers with retrieval off, legacy lookup and contextual lookup using the same provider, image and campaign fixture. Score supported recommendations, incorrect claims, unnecessary questions, citation validity, provider calls, time to first useful answer and gameplay impact. Compare with the proposed targets and derive cost budgets from C0 before rollout.
- [ ] Report sample counts, p50/p95 and target misses by path, provider and cache state. Separate fallbacks, cancellations and escalations. Test exact questions, the Atlas screenshot, repeated follow-ups and a dependent comparison. Simulate slow host responses and verify the limits without counting degraded replies as grounded successes.

### C5 evaluation, H5 integration, and rollback rehearsal

Full tables, host-only H5 timings (`coplayer-content-host` PR [#18](https://github.com/luccazii/coplayer-content-host/pull/18), commit `ad2ddf4c32443abd33807dc0cf59f37a3b40810c`, replacing provisional `44a77651` and superseded `64f290c4`; no desktop planner or provider acceptance inferred), cost-budget derivations, compatibility matrix, security audit, and offline reproduction commands live in the [C5 pilot evaluation and rollback report](contextual-retrieval-c5-report.md).

- **Rollout, actual HTTP caps, and restart-required legacy mode (`PoE2RetrievalMode`, `rules_service.rs`, `client.rs`, `client/discovery.rs`):** Contextual planning stays **OFF by default** (`COPLAYER_POE2_PLANNER` unset -> `Discovery` mode). Inside desktop turn orchestration (`rules_service::execute_batch`), actual wire HTTP request caps (`1` for Fast, `1` for Contextual including ungrouped `groups: []` plans, `2` for Deep) are enforced via `HttpBudget` across both `404`/`405` legacy fallback and `401` OAuth refresh+retry in `client.rs::post_search` before `rules_service.rs` accounting. Unbounded callers (`client::run_lookup`, MCP `search_for_mcp`) fall back once on ungrouped `404`/`405`, strip `comparison_groups`, and clamp both outbound requests and inbound response filtering (`validate_and_filter_response`) to legacy `5`-item / `6144`-byte bounds. Start Coplayer with `COPLAYER_POE2_PLANNER=1` (or `COPLAYER_POE2_RETRIEVAL_MODE=contextual`) to opt into the pilot; **restart Coplayer** with `COPLAYER_POE2_RETRIEVAL_MODE=legacy` to roll back immediately (overrides `COPLAYER_POE2_PLANNER=1`, routes directly to 1-request `/v1/search`, and preserves validated MCP labels alongside generic questions).
- **Automated C5 adversarial, security, rubric, HTTP-cap, and rollback suite ([eval.rs](../src-tauri/src/knowledge/eval.rs)):** 13 automated Rust tests verify pilot defaults and legacy kill-switch precedence, old-desktop/new-host real HTTP `/v1/search`, strict HTTP caps inside `execute_batch` across both `404` fallback and OAuth `401` retry (Fast, Contextual ungrouped, Deep, and unbounded MCP), 6-label Atlas legacy `404` fallback clamping to `<= 5` items and `<= 6144` bytes against limit-ignoring fixtures, live resolver `vocabulary.json` v12 -> v11 swap via `TestVocabRootGuard`, snapshot (`12 -> 11`) rollback with `409 Conflict` pinning and production `orchestrate_retrieval` wiring, exclusive `proof-0.2/runtime-home` fail-closed guards (missing `HOME`, symlinks, hardlinks, permissive mode, `runtime.toml` mismatch, API key, tampered binary), production `protocol.rs` completion (`LiveTurnAccumulator`) and incremental private `.local/c5-audit/` per-reply evidence capture surviving interruption, primary/refinement timeout and failed-step-2 degradation plus `404/200` retry not Deep, signed exact numeric token and mechanical claim checks (preserving `-150%` vs `+150%` direction, rejecting `"Electricity concede 50% de dano"` against `150%`, and deferring uncertain claims to `NeedsManualAudit`), slow-host timeouts (0 grounded), mid-lookup cancellation, and negative controls.
- **Baseline replay and offline desktop loopback benchmark:** `replay_contextual_baseline` matched 11/11 enabled PoE2 `1.0.1.2.2` frozen cases (112.25 ms cold vocab load; 0.026–0.100 ms warm). `c5_benchmark_loopback_paths` (n=25 per bucket) measured warm miss/hit p95s of 1.03/0.96 ms (Fast), 1.70/0.91 ms (MCP `search_for_mcp`), 1.73 ms (`mcp_legacy`, 1 req), 2.03/0.91 ms (Contextual 8-option batch), 16.97 ms (Deep 2-batch), and 906.17 ms across 5 slow-host timeout runs (0 grounded successes, 5 degraded fallbacks). Host-only H5 release-mode loopback PostgreSQL p95s (`ad2ddf4c`) remain separate: 96.58 ms single warm miss (334.94 ms cold, 5.57 ms 200 hit, 5.15 ms 304 hit), 135.71 ms 8-option warm miss (5.97x faster p50 vs. 8 sequential requests), 148.58 ms dependent 2nd request, 270.35 ms Deep pair, 0% timeouts across 260 requests.
- **Verified synthetic eight-case live Codex replay (`gpt-6.3-astra`, exclusive `proof-0.2/runtime-home` ChatGPT subscription, `n=1` per scenario):** Executed once after full preflight verification (desktop closed, `0700` non-symlink managed home, exact `runtime.toml`, pinned runtime `0.180.0`, per-turn refreshed `account/read`, private `0600` `.local/c5-audit/` capture, superseding `fe88d60` whose credential provenance was unproven). Across 8 turns (`0` paid API calls, `0` user data, `0` call-cap violations): `25/25` citations verified (`100%`, `0` rejected), `0/8` fabricated numbers/citations/prices, `1` fully manually verified grounded (`atlas-choice` `miss_200`), `2` grounded core with minor unverified extrapolations (`gem-en` scaling advice; `atlas-choice` `warm_hit_304` 2 table-cell wordings), `2` ungrounded conditional controls (`RetrievalOff`, `Legacy`), and `3` degraded fallbacks (`atlas-sale` step-1 4 s timeout, `atlas-deep` step-2 4 s timeout with 8/8 accurate retained primary citations, `atlas-slow-host` lookup timeout). Fast first-text target (`<= 3 s`) was met on `gem-en` (`2.43 s`), while Contextual (`7.03–8.46 s` first useful, `12.99–13.75 s` complete) and Deep (`18.88 s` complete) missed targets and exposed `4 s` planner timeout pressure on `gpt-6.3-astra`.
- **Open acceptance items:** C5 checkboxes remain open pending planner latency/timeout resolution (`gpt-6.3-astra` hit the `4 s` step budget on follow-up and Deep refinement), OpenCode Go live provider benchmarks and cost derivation, multi-sample (`n >= 20`) live provider p50/p95 sweeps, real in-game PoE2 screenshot validation (Milestones B–C), WAN/non-macOS checks, and production host deployment before default activation.
