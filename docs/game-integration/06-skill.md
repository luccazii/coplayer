# 06 · Specify the coplayer-add-game skill

[Integration plan](README.md) · Previous: [Convert a custom campaign in place](05-conversion.md) · Next: [Integrate Big Ambitions through the skill](07-big-ambitions.md)

**Prerequisites** — 05 and the validated contract, test matrix and conversion path.

Deliver a reusable integration workflow for an LLM working across both repositories. The skill is a future implementation deliverable. This plan defines its behavior.

## Inputs and discovery

- [ ] Read the requested title, target level, supported platforms, source permissions, repository instructions and current revisions. Check both registries for aliases and existing profiles.
- [ ] Identify shared capabilities and gaps. Reuse existing adapters. If a new shared behavior is required, isolate its rationale and tests before adding game-specific work.
- [ ] Define a repeatable example invocation such as `$coplayer-add-game Big Ambitions` and document how the skill locates both projects.

## Execution checklist

- [ ] Desktop: create the Rust module, register metadata, instructions, memory and terminology. Supply fixtures, test custom conversion and verify the standalone path.
- [ ] Host: for knowledge-enabled games, register approved sources, vocabulary, release rules and evaluation cases. Stage eligible records separately from production activation.
- [ ] Derive the test list from phase 03. Run universal, declared capability and game-specific checks. Report native steps that require an available game or operator.
- [ ] Keep game research, code generation and evaluation separate from human approval of publication and resolution of memory conflicts.

## Acceptance

- [ ] Dry-run the workflow on Victoria 3 without overwriting its module. An existing registration should produce a comparison report. A second run must not duplicate IDs, notes or tests.
- [ ] Exercise missing sources, ambiguous identity and an unavailable host. Report blocked capabilities without manufacturing results.
- [ ] Return a handoff listing both revisions, changed files, capability matrix, tests, evidence, pending approvals, rollback path and next action. Check that a fresh session can resume from it.
