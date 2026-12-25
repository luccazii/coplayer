# M1. Restore recent conversation history

[Phase index](README.md) · 1.3 follow-up · C03, C05, A01

## Implementation

1. Replace the single-exchange lookup with a bounded SQLite read keyed by the original campaign, chat and target message. Include completed exchanges only. Exclude local-only, queued, running, cancelled, failed and interrupted work. For a saved message, stop strictly before its original position, even when it is sent days later.
2. Build a provider-independent request in Rust. Keep player text, assistant reply, timestamp, original version and DLCs, and attachment references together. Use a stable insertion order to resolve equal timestamps.
3. Reserve capacity for instructions, the current request and images, campaign context, and output. Use the selected model's token accounting or a tested conservative estimate. Fill the remainder newest first with consecutive complete exchanges. Stop before the first exchange that cannot fit. Send the selected exchanges oldest first and report omitted counts. Preserve the full local record.
4. Remove the 4,000-character cut. The dynamic budget replaces the earlier fixed turn and byte limits for text. If no exchange fits, send the valid current request alone with an omission signal. Surface an oversized current request before sending it. Keep protocol encoding inside the adapter.

## Acceptance scenarios

The orchestrator decides when to validate. These checks can be grouped with other phases and do not need to run at every phase boundary.

- Test three exchanges, equal timestamps, a Unicode response with a useful detail past character 4,000, exact budget boundaries and an oversized previous reply. Verify ordering, omissions and intact text.
- Send a saved local message after later replies exist. Inspect the assembled request for future turns, excluded statuses, another chat and another campaign.
- In the native app, ask a third question whose answer depends on the first exchange and is absent from the second. Repeat after restart.
