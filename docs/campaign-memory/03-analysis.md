# M3. Return the reply and memory proposals together

[Phase index](README.md) · Requires M2, 1.4 and 2.1 · T01, T03, H01–H04

## Implementation

1. First verify structured output with the bundled runtime, actual subscription and synthetic images. Test a single request containing current and historical images. Record model, limits, completion behavior and whether partial reply text can be separated reliably. A local schema declaration alone cannot establish support.
2. Define a versioned result containing a readable reply and zero or more proposed changes. Each change identifies a field, typed value, optional unit, evidence reference, observation time and whether it is a statement, observation, inference or suggestion. Bind references to the submitted request in Rust. Never accept model-selected database destinations.
3. Resolve reply presentation before shipping. Streaming requires extracting only readable text across split chunks. Waiting for completion needs progress and cancellation throughout. Neither path may expose raw structured output or apply partial changes.
4. Pass validated proposals to M4 only after terminal success. If the reply is readable but changes are malformed, retain the reply, indicate that memory was unchanged and discard the change set. If the provider rejects the format, record the failure and revisit the contract. Never silently retry, switch billing modes or issue a second extraction request.

## Acceptance scenarios

The orchestrator decides when to validate. These checks can be grouped with other phases and do not need to run at every phase boundary.

- Exercise empty changes, malformed output, unknown evidence IDs, cancellation mid-response, interrupted restart and a late result after switching chats. Check request identity and terminal status.
- Verify one subscription call per explicit send, no partial writes or leaked metadata, and a readable native response. Document the presentation decision and real provider evidence before enabling writes.
