# Game integration baseline

Use Victoria 3 as the reference and Big Ambitions as the second real integration. The goal is to add a title through standard Rust modules, a repeatable LLM skill and automated checks while keeping shared behavior stable.

This is a planning track across [Coplayer](../../README.md) and [coplayer-content-host](https://github.com/luccazii/coplayer-content-host/blob/main/docs-ai/README.md). It complements the [host onboarding checklist](https://github.com/luccazii/coplayer-content-host/blob/main/docs-ai/07-add-game.md). Existing implementation milestones and native acceptance remain unchanged.

## Execution order

Follow the phases in order. The desktop owns campaigns, capture, memory and provider context. The host project owns the importer, source policy, release management and search. Each phase describes the work on both sides or the boundary that must remain unchanged.

- [ ] 01 · [Audit Victoria 3](01-audit.md)
- [ ] 02 · [Define shared contracts and isolate game rules](02-contracts.md)
- [ ] 03 · [Define support levels and automated tests](03-quality.md)
- [ ] 04 · [Verify Victoria 3 parity](04-parity.md)
- [ ] 05 · [Convert a custom campaign in place](05-conversion.md)
- [ ] 06 · [Specify the coplayer-add-game skill](06-skill.md)
- [ ] 07 · [Integrate Big Ambitions through the skill](07-big-ambitions.md)
- [ ] 08 · [Validate isolation, regressions and scalability](08-scale.md)

## Working agreement

- Read both repositories’ instructions and check the actual revisions before starting. Keep implementation docs and PRs in English and player-facing text in Brazilian Portuguese.
- Keep search optional and off by default. Record support as Native, Specialized or Advanced using the [quality matrix](03-quality.md). Big Ambitions targets Specialized. The online-only rule applies to its knowledge sources.
- Treat detailed migration and adapter designs as proposals to verify against the target revisions. Scope changes to a shared contract must include a concrete failing case.
- Use synthetic campaigns and authorized test data. Keep credentials, private game content, real screenshots and raw provider exchanges out of version control.

## How to resume

Check each task only after verification. Update the index when the phase passes. For the next session, append a short record to the phase file with the date, both commit IDs, environment, commands or manual actions, expected and observed results, sanitized evidence, unresolved blockers and next action.

Run the relevant repository checks for implementation changes. Include `npm run build`, `npm run check:rust` and affected desktop tests, plus `npm run build:desktop` for desktop integration changes. Run affected importer and server tests against isolated data. A build alone cannot prove native behavior.

The final decision depends on two independent results. Victoria 3 must preserve its verified behavior, and Big Ambitions must pass its declared capabilities without game-specific changes to shared logic.
