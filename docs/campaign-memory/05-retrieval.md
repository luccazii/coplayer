# M5. Select relevant campaign context

[Phase index](README.md) · Requires M4 and roadmap 2.2 · C04, C05, A07, H04

## Implementation

1. After each successful analysis, refresh the local summary from validated campaign records. Include objectives, priorities, known situation, decisions and open questions. Track source, observation time, configuration and correction status. Keep the previous summary when no facts change.
2. On explicit send, reserve a bounded portion of the M1 budget for essential campaign context. Add relevant facts using the question, matching indicators, goals and configuration. Prefer current confirmed records and deduplicate repeated facts. Keep older observations labeled for comparisons. Never present uncertain suggestions as decisions.
3. Use only structured campaign knowledge across chats. Raw messages, assistant replies and original images stay in their chat. Filter by campaign before ranking. Keep the campaign name local. When sending an older saved message, exclude later knowledge from its historical context and prevent stale output from overwriting newer facts.
4. Keep the local history intact when context is full. Drop lower-ranked optional details before displacing current input. Avoid a second model call for retrieval.

## Acceptance scenarios

The orchestrator decides when to validate. These checks can be grouped with other phases and do not need to run at every phase boundary.

- Record a debt constraint in an economy chat. Open a diplomacy chat in the same campaign and ask about a costly treaty. Verify that the constraint is available with its origin and no raw transcript or screenshot.
- Repeat in another campaign with similar field names. Inspect the request to verify that no first-campaign fact leaked.
- Check an unrelated question, a stale observation, a corrected value, an older saved message and an exhausted budget. Verify deterministic selection after restart.
