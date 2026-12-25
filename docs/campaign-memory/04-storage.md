# M4. Persist trustworthy campaign facts

[Phase index](README.md) · Requires M3 · A02, A04, A05, H04

## Implementation

1. Add a versioned SQLite migration for campaign facts, observations, source links, pending confirmations and revisions. Preserve existing messages and attachments. Do not infer facts from unsent drafts or silently reprocess old chats.
2. Store shared concepts such as objectives, ordered priorities, confirmed targets, decisions and open questions separately from dynamic game indicators. Use stable keys, typed values, units, observation times and source references. Keep the original configuration for each observation. Avoid duplicate indicators when labels vary.
3. In Rust, validate evidence against the original campaign, analysis and submitted sources. Apply supported statements and clear observations automatically. Treat uncertain readings, conflicting goals and priority changes as pending. A confidence score alone is insufficient. Preserve player control over goal metrics, deadlines, priority exceptions, game version and DLC confirmation.
4. Offer confirmation or dismissal in the originating conversation. Keep existing values until confirmation. A hypothetical country change or a recommendation is never proof of an action.
5. Commit each validated change set atomically after success, keyed by analysis ID and guarded by the campaign revision. Recheck stale conflicts before applying. Preserve the readable answer if memory fails, show the failure and keep the previous state. Handle duplicate completion events and rollback without resending.

## Acceptance scenarios

The orchestrator decides when to validate. These checks can be grouped with other phases and do not need to run at every phase boundary.

- Migrate a populated database and reopen it. Check unchanged drafts, configuration history, prior replies and attachment links.
- Compare “Estou jogando com o Brasil” with “E se eu jogasse com a Argentina?”. Only the first establishes a fact. Test rejection, confirmation and a conflicting late result.
- Simulate a failed write, duplicate completion, cancellation, restart and campaign switch. Verify no partial, duplicate or misdirected changes.
