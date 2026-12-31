# Phase 01 evidence · Victoria 3

2026-12-26 · macOS · Rust 1.99.1 · [Phase checklist](01-audit.md)

**Audit result.** The current client and host understand labeled version fallback. The registration path still duplicates identifiers, DLC coverage and source rules. Preserve the reference behavior before adding another real game. No runtime code changed.

| Input | Revision and scope |
| --- | --- |
| [Desktop](https://github.com/luccazii/coplayer/tree/2794df46078854e21732d7dcb5790b7a5415585f) | 2794df46078854e21732d7dcb5790b7a5415585f, main |
| [Host](https://github.com/luccazii/coplayer-content-host/tree/9d1a7634cfc78ed1fcff12a3fdc402e3d97d8a2a) | 9d1a7634cfc78ed1fcff12a3fdc402e3d97d8a2a, phase 06B branch. GitHub comparison with main 49b7ce201266f05ca028f33c54d8d0b6fc79af7a returned zero changed files. |

Tests used isolated Git exports, local desktop build dependencies and the existing bundled runtime. Paths below are relative to the desktop's [Rust source](../../src-tauri/src/) or the host root. The desktop and importer ran separately. The server path was inspected in source.

## Trace · “Quanto custa a ferrovia?”

1. **Select.** In `commands.rs`, game_catalog returns game/mod.rs catalog entries. campaign_create delegates to storage/campaigns.rs. GameSelection resolves a preset before persisting a campaign and configuration. Victoria 3 requires a version (trimmed, at most 80 bytes) and confirmed DLC selection. The desktop permits free text while host release matching expects dotted numeric versions.
2. **Capture and assemble.** The Victoria preset supplies macOS process names “victoria 3” and “victoria3”. platform/target.rs uses the campaign matchers for automatic detection. platform/capture.rs binds requested captures to the draft. storage/messages.rs prepares history and attachments for the source chat, selects campaign context through memory/retrieval.rs and freezes configuration, IDs and retrieval settings for the job.
3. **Prepare the index.** In the host, importer/data/catalog.json resolves victoria_3 and the permitted destination. importer/src/extraction/mod.rs selects the adapter. The synthetic 1.0 fixture maps ferrovia to rail. Validation checks game ownership, conditions and provenance. Installation extraction stays local. For eligible packages, server/src/actions/knowledge.rs validates the source, stages the import and activates a snapshot for the expected game. The offline test reads the fixture directly.
4. **Search.** commands.rs chat_send composes profile instructions. With search enabled and configured, knowledge/games.rs maps victoria3 to victoria_3 and folds the question to the approved term ferrovia. knowledge/client.rs builds a bounded SQL request with version, policy and applicable DLCs. The index receives no raw question, screenshot, campaign name or history. Disabled search, an unsupported game or no local terms produces no index request.
5. **Filter.** The host's server/src/actions/knowledge/retrieval.rs selects an active game release and applicable evidence. The client rejects a foreign game, missing snapshot, unresolved release or unlabeled mismatch. It filters shareable evidence before provider submission.
6. **Persist.** provider/structured.rs encodes the analysis with the original request context and eligible evidence. The retrieval callback stores the status against the message. The completion callback calls finish_chat_analysis with the original evidence map and memory revision. Verify the stored analysis against its source chat even if selection changes.

### Version behavior at these revisions

The client requests fallback_latest. The host prefers an exact candidate, then a numeric prefix of up to two components, then the latest numeric release. Under exact-only policy a unique match is required. The client accepts an exact version without a tier only when it matches the nonempty request. A minor fallback must echo the requested version. Latest fallback must echo the optional request. Preserve separate source labels for patch facts, evergreen notes and removals.

The [06B contract](https://github.com/luccazii/coplayer-content-host/blob/9d1a7634cfc78ed1fcff12a3fdc402e3d97d8a2a/docs-ai/06b-dynamic-versioning.md) matches both source paths for labeled fallback. Desktop mock tests passed for labeled fallback, rejection of unlabeled changes, evergreen provenance and removal filtering. Database selection and visible PT-BR labels need paired verification.

## Catalog comparison

All seven titles below are selectable. The last column compares the desktop knowledge list with the importer catalog. Declaration alone does not prove an active snapshot contains matching facts.

| Desktop label | Normalized key | Knowledge list / importer |
| --- | --- | --- |
| Voice of the People | voice_of_the_people | present / present |
| Colossus of the South | colossus_of_the_south | present / present |
| Sphere of Influence | sphere_of_influence | present / present |
| Pivot of Empire | pivot_of_empire | present / present |
| Charters of Commerce | charters_of_commerce | present / present |
| National Awakening | national_awakening | absent / absent |
| Iberian Twilight | iberian_twilight | absent / absent |

Confirmed no DLCs maps to an empty list. Unknown status maps to no list. Unmapped labels survive normalization. Preserve the distinction between selection and coverage.

[Alias inventory](../../src-tauri/src/knowledge/games.rs) covers ferrovia (ferrovias, rail, building_railway), aço, carvão, steam, experimental, electric and diesel trains, engines, transport, infrastructure, railway technology, wooden and steel passenger carriages, and employment/subsidies. The same “ferrovia” trigger is local to each game. Frontier Ledger is a synthetic control.

## Couplings and regression probes

Test names below are searchable fragments. “Add” marks proposed checks for the next phases.

| Owner and source | Behavior to protect or gap to resolve | Regression probe | Destination |
| --- | --- | --- | --- |
| Desktop game/mod.rs and storage/games.sql | Omitted legacy selection and populated v5 migration bind victoria3. Unknown explicit IDs must fail. | v6_migrates_populated_v5, catalog_resolves_policy | Compatibility adapter |
| Desktop game/victoria3.rs and platform/target.rs | Keep process names, fiscal triggers and commodity aliases scoped to Victoria. | campaign_matchers_never_fall_back, generic_indicators_do_not_inherit | Game module |
| Desktop knowledge/games.rs | A second allowlist, ID translation, instructions and aliases can drift from the preset. | local_alias_resolution, v7_knowledge_settings, add registry consistency test | Shared registry plus legacy ID adapter |
| Desktop storage/campaigns.rs and provider/structured.rs | A custom profile survives restart and branching. Old configurations currently depend on campaign identity. | custom_game_survives, add historical conversion replay in 05 | Compatibility adapter |
| Desktop storage/messages.rs and commands.rs | Keep attachments, results and memory scoped to the original request. | chat_analysis_keeps_attachments, cancellation_during_in_flight_retrieval | Shared contract |
| Desktop knowledge/client.rs and host server/src/actions/knowledge/retrieval.rs | Preserve labeled fallback, unknown DLC states and game checks. | retrieval_handles_labeled_version_fallback, add paired DLC matrix | Shared contract |
| Host importer/data/catalog.json and importer/src/extraction/mod.rs | Adapter dispatch names two IDs even for notes. Keep installation files local. | adapters_share_contract_in_either_order, add third notes-only game | Shared reader plus game adapter |
| Host server/src/actions/knowledge.rs, validate_import_input | Missing source is explicitly rejected for two IDs. Apply the same rule to new registered games. | Add third registered game with missing source, assert rejection | Shared contract |
| Host importer/src/refresh/checkpoint.rs | Removal drafts depend on building, production_method, law, technology and good. Another kind may never produce a notice. | refresh_generates_pending_removal_drafts, add non-Victoria kind | Game policy |
| Host importer/src/validation.rs | PilotQuality imposes Victoria’s case counts on every title using it. | detects_baseline_drift, add alternate valid distribution | Game evaluation policy |
| Host importer/src/lib.rs | verify_isolation_suite and evaluate_synthetic_lookup hard-code two IDs and expected answers. | verifies_cross_game_isolation, add data-driven third fixture | Shared runner with game fixtures |

## Reproduction and results

From the desktop root with dependencies and runtime available:

```sh
npm run build
npm run check:rust
cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --quiet
```

Build, formatting and Clippy passed. All 90 desktop Rust tests passed. The synthetic cases preserved a populated v5 workspace under victoria3, rejected an unknown registered ID and kept a custom campaign's name and configuration on reopen. A custom title normally has no knowledge identity. The explicit Frontier Ledger fixture alias is an exception.

From the host's importer directory:

```sh
cargo test --offline --locked
cargo run --offline --locked -- verify-isolation
cargo run --offline --locked -- dry-run --game victoria_3 --source synthetic \
  --eval-manifest data/eval/victoria_3.pilot_cases.json \
  --baseline-manifest data/eval/victoria_3.baseline_no_retrieval.json
```

All 22 importer tests passed (3 unit, 6 refresh, 7 scope, 6 extraction). Initial sandbox runs denied loopback listeners in six desktop tests and one importer test. Both suites passed on retry with local listeners permitted.

| Synthetic case | Observed result |
| --- | --- |
| iso-01-v3-rail-cost | Victoria 3 returned 12 units of steel. |
| iso-02-fl-rail-cost | Frontier Ledger returned 4 units of wood for the same question. |
| iso-03-fl-steam-trains-absent | No matching steam trains in Frontier Ledger. The desktop alias test also produced no terms. |
| iso-04-unknown-game-rejected | Missing identity was rejected without fallback. |

All four checks passed. These are synthetic values and retrieval-level abstentions. They do not establish gameplay costs or provider behavior.

### Frozen comparison set

Both synthetic fixtures use 1.0, revision synthetic-stage01-v1. The Victoria dry run counted four entities, five aliases, three facts and two notes. Preserve the following files under importer/data at the pinned host revision.

| File | SHA-256 |
| --- | --- |
| eval/victoria_3.pilot_cases.json | `4d7e15d6d4037cfebf0e9c2147a13f34fd9a502dcfdec3b8760ef4a6eaa8a685` |
| eval/victoria_3.baseline_no_retrieval.json | `7b8a661bb8e280c31abef3c8e7af9fbfd90878649becbb7cc91eea6efb929da7` |
| fixtures/victoria_3.synthetic.json | `b053315f755c3a7468b878bf98d7c8dde7fbac07c152eb7a5e7ccdc846177a60` |

The reference validated 20 PT-BR cases, split 10 development and 10 final, with 8 numeric, 4 prerequisite, 4 conceptual and 4 abstention cases. All 20 provider_observation fields are null. This verifies alignment only.

## Handoff

- **Phase 02** can start from the registry, source eligibility and compatibility boundaries above. Preserve both historical identifiers. Do not silently extend DLC coverage.
- **Phase 04** must still verify native macOS targeting, capture, visible fallback labels, live provider answers and abstentions with search off/on, and the paired database-backed service. No native game session, subscription request or database-backed search was run here.
- **Phase 08** still requires two real titles. The synthetic control cannot satisfy that criterion.
