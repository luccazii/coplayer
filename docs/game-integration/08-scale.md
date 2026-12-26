# 08 · Validate isolation, regressions and scalability

[Integration plan](README.md) · Previous: [Integrate Big Ambitions through the skill](07-big-ambitions.md)

**Prerequisites** — 07 plus comparable evidence from 01 and 04.

Demonstrate that both real titles can coexist, change and recover independently. Synthetic fixtures remain useful for failure injection. They cannot establish real multi-game acceptance.

## Paired checks

| Action | Expected result |
| --- | --- |
| Ask about a shared term in both campaigns, then reverse order with warm caches | Evidence, prompts and memory belong to the originating game and configuration. |
| Switch games during a delayed reply or cancel and retry | No cross-chat write, duplicate analysis or foreign citation. |
| Restart with both campaigns saved | Identity, version, history and selected context survive. |
| Disable search or break connectivity | Standalone analysis remains available. No unrelated fallback evidence appears. |
| Activate, disable and roll back one title while querying the other, then swap | Only the intended snapshot changes. The other game’s evidence stays stable. |

## Desktop and host checklist

- [ ] Run the paired checks with representative PT-BR questions and isolated test snapshots. Compare game IDs, release labels, evidence IDs, memory references and final provider context.
- [ ] Replay Victoria 3’s frozen set and Big Ambitions’ six-area cases. Report correct, unsupported, conflicting and abstained results separately, plus latency and sample counts under equivalent conditions.
- [ ] Compare the integration diff with the baseline after phase 06. Classify changes as game content, module, registration, test or shared logic. Record manual edits outside the skill and their cause.
- [ ] Treat changes to shared logic for an existing capability as a baseline gap. Fix the common path, update the skill and repeat the affected cases. Document genuinely new capabilities separately.

## Acceptance and recovery

- [ ] Verify no cross-game leakage, no unresolved reference regression, independent rollback and no edits to another game’s behavior. Report each title’s earned level and platform evidence.
- [ ] For failures, disable only the affected knowledge release, restore its previous approved snapshot and rerun both directions. Preserve campaign history.
- [ ] Publish a sanitized comparison with revisions, test results, unresolved gaps and a recommendation for the next title. Mark native or live checks pending wherever direct evidence is missing.
