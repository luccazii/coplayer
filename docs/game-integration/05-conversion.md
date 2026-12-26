# 05 · Convert a custom campaign in place

[Integration plan](README.md) · Previous: [Verify Victoria 3 parity](04-parity.md) · Next: [Specify the coplayer-add-game skill](06-skill.md)

**Prerequisites** — 04 and the historical identity tests from 02.

Let the player explicitly choose a native profile for an existing custom campaign. Keep its ID, chats, drafts, attachments and earlier analyses. Adding a title to the catalog never triggers a conversion.

## Desktop checklist

- [ ] Offer a PT-BR confirmation showing source, target and applicable version/DLC requirements. Check that the target is registered. Cancel without writes.
- [ ] Plan a SQLite migration around the immutable campaign game and configuration triggers in src-tauri/src/storage/games.sql. Associate old configurations with their original profile. Preserve old messages even when their version was optional.
- [ ] Proposed transaction: reject active capture or analysis, recheck the current revision, append the native configuration and conversion record, mark technical memory pending and commit once. Refresh automatic window detection. Preserve manual selection.
- [ ] Resolve historical analyses against their source configuration, including an older message first analyzed after conversion. Use the new profile for new requests.

## Memory and host boundary

- [ ] Run the LLM review after commit. Preserve goals and preferences. Keep time-sensitive observations dated. Present conflicting evidence to the player before treating it as resolved.
- [ ] Keep pending facts out of confirmed context, including summaries and retrieval ranking. Existing re-evaluation priority alone cannot enforce this. Preserve original evidence and record the player’s resolution.
- [ ] Resume an interrupted review idempotently. Proposed behavior allows continued chat with confirmed context while review is pending.
- [ ] Use the existing search contract for approved terms only. Keep campaign migration, chat history and conflict resolution local to the desktop. No host schema change is expected.

## Acceptance

- [ ] Test cancellation, double confirmation, stale state, concurrent capture, partial failure, restart, provider outage and conflicting balances. A failure before commit leaves the campaign unchanged.
- [ ] Assert one campaign, stable IDs, readable attachments, original analysis provenance and one native transition. Verify a resolved conflict cannot reappear after retry.
