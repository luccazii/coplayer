# 03 · Define support levels and automated tests

[Integration plan](README.md) · Previous: [Define shared contracts and isolate game rules](02-contracts.md) · Next: [Verify Victoria 3 parity](04-parity.md)

**Prerequisites** — 02 and a working registry fixture.

Deliver a reusable test matrix and an internal support report for each title. Record the highest cumulative level backed by passing evidence. A local setting or a temporary outage does not change that level.

| Level | Required evidence |
| --- | --- |
| Native | Select the built-in profile, capture the intended window on a named platform, apply the right instructions and restore campaign memory after restart. |
| Specialized | Pass Native, retrieve versioned knowledge and verify factual answers, missing evidence and compatibility behavior. |
| Advanced | Pass Specialized and demonstrate a named title-specific integration with its own failure cases. |

## Desktop checklist

- [ ] **Universal tests.** Exercise identity, configuration, history, memory, restart, cancellation and cross-game isolation. Include unknown IDs and out-of-order replies.
- [ ] **Capability tests.** Select cases from declared features. Exercise capture targeting, DLC states, optional search and outages where applicable. Fail validation when a required capability has no test.
- [ ] **Game tests.** Check local terminology, appropriate guidance and unsupported claims with PT-BR questions. Reserve final cases separately from development prompts.

## Content host checklist

- [ ] Move the exact 8 numeric, 4 prerequisite, 4 conceptual and 4 abstention distribution into the Victoria 3 pilot policy. Preserve the 10/10 split. Allow other games to define their own coverage.
- [ ] Validate provenance, releases, removal notices, update and rollback. Compare equivalent cases with retrieval disabled and enabled.
- [ ] Record expected facts, acceptable uncertainty, forbidden assertions and evidence references before evaluation. Keep assertions about retrieved evidence distinct from judgments about generated answers.

## Acceptance

- [ ] Prove a missing required test, wrong-game result and unsupported numeric claim fail their respective checks. Mark unavailable native runs pending.
- [ ] Report results by title, platform, capability and test family. A skipped required check blocks promotion. Do not infer Windows or SteamOS support from macOS.
