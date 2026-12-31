# 01 · Audit Victoria 3

[Integration plan](README.md) · Next: [Define shared contracts and isolate game rules](02-contracts.md)

**Prerequisites** — None. Record the two starting revisions before changing either project.

Produce a map of the current Victoria 3 path and a reproducible comparison set. Preserve the behavior players rely on, including old campaigns.

## Desktop checklist

- [x] Trace one railway question from game_catalog and campaign creation through capture, memory retrieval, provider input and saved analysis. Follow [core contracts](../core-contracts.md) and inspect src-tauri/src/{game,knowledge,storage,provider}.
- [x] Record how victoria3 maps to victoria_3. List legacy defaults, supported processes, version and DLC rules, aliases and knowledge eligibility. Compare selectable DLCs with indexed coverage individually.
- [x] Save synthetic expectations for a pre-existing campaign, an unknown game and a custom game. Separate the legacy creation default from lookup of an unknown identity.

## Content host checklist

- [x] Trace the same question through importer/data/catalog.json, adapter dispatch, validation, snapshots and retrieval. Inventory hard-coded IDs in provenance checks, removal detection and evaluation.
- [x] Preserve the 20 railway cases, development/final split, no-retrieval reference and fixture versions. Identify missing live observations explicitly.
- [x] Compare the checked-out desktop and host against [06B](https://github.com/luccazii/coplayer-content-host/blob/main/docs-ai/06b-dynamic-versioning.md). Record supported fallback behavior per client revision.

## Acceptance

- [x] For every coupling, name the source file, owner, expected behavior, regression test and destination (shared contract, game module or compatibility adapter).
- [x] Reproduce one supported lookup and one abstention. Record automated, native and live evidence separately. Carry unverified native behavior into phase 04.

## Verification

2026-12-26 · [Audit findings, pinned inputs and reproduction steps](01-evidence.md). Native and live-provider parity remains pending in phase 04.
