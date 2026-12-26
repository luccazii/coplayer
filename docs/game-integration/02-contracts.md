# 02 · Define shared contracts and isolate game rules

[Integration plan](README.md) · Previous: [Audit Victoria 3](01-audit.md) · Next: [Define support levels and automated tests](03-quality.md)

**Prerequisites** — 01 and its coupling inventory.

Deliver a typed Rust contract with a narrow registration point in each repository. Keep the desktop usable without the host. The following boundaries are proposed for implementation.

## Desktop checklist

- [ ] Extend the existing GamePreset where possible. Assign a stable identity, display metadata, version and DLC policy, process matchers, prompt, memory indicators, vocabulary and supported capabilities.
- [ ] Preserve persisted victoria3 values. Resolve the historical knowledge key victoria_3 explicitly at the boundary. Reject duplicate IDs, alias collisions and undeclared mappings during validation.
- [ ] Derive UI choices and knowledge eligibility from the registry. Keep Vue presentation in PT-BR, OS window discovery in platform adapters and business logic in Rust.
- [ ] Bind the game and configuration to each request. Unknown identities and custom names must never inherit another title’s evidence.

## Content host checklist

- [ ] Reuse the [catalog and importer](https://github.com/luccazii/coplayer-content-host/blob/main/importer/README.md). Separate common curated-note parsing from title-specific extraction. Keep installation parsing in the Victoria 3 adapter.
- [ ] Validate source, allowed destination and game identity for every registered game. Reject absent or disallowed origins before activation.
- [ ] Scope refresh, removal detection, caches and rollback by game and applicable release. Preserve shared endpoints and storage unless a documented gap requires a change.

## Acceptance

- [ ] Run a cross-repository compatibility fixture for IDs, version semantics, DLC coverage and capabilities. A selectable DLC without indexed evidence cannot silently acquire coverage.
- [ ] Register a synthetic profile using only the declared extension points. Verify duplicate registration fails, unknown games yield no evidence and standalone campaigns still work.
- [ ] Review the diff for game-specific branches in shared logic. Record any new shared capability with a failing example and a regression test.
