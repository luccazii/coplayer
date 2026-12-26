# 04 · Verify Victoria 3 parity

[Integration plan](README.md) · Previous: [Define support levels and automated tests](03-quality.md) · Next: [Convert a custom campaign in place](05-conversion.md)

**Prerequisites** — 03 and the frozen phase 01 comparison set.

Move the reference game behind the common contract before relying on it to evaluate another title.

## Desktop checklist

- [ ] Register the Victoria 3 module and preserve its original prompts, memory fields, process matching and configuration semantics. Keep legacy IDs readable across restart.
- [ ] Reopen a synthetic legacy campaign with and without confirmed DLCs. Verify chat order, attachments, selected game, version and memory provenance.
- [ ] Compare provider inputs for the same railway question with search off, on and unavailable. Verify only approved search terms reach the index.
- [ ] Exercise the native macOS capture and chat path with operator-approved test material. Record any remaining manual checks under [desktop acceptance](https://github.com/luccazii/coplayer-content-host/blob/main/docs-ai/06-desktop.md).

## Content host checklist

- [ ] Replay the frozen 20-case manifest. Compare evidence IDs, units, prerequisites, abstentions and release labels against phase 01. Investigate differences before changing expectations.
- [ ] Exercise exact release, labeled fallback where supported, evergreen guidance and removed facts. Never silently combine numeric facts across patches.
- [ ] Confirm installation-derived material stays local and only permitted notes reach the private service.

## Acceptance

- [ ] Produce a before/after table with case ID, observed delta, disposition and supporting test. Resolve unexplained regressions before claiming parity.
- [ ] Verify the reference game still works with the host disabled. Separate synthetic search results from native and live provider observations. Keep outstanding checks visible in the handoff.
