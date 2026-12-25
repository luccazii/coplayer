# M2. Reuse recent screenshots automatically

[Phase index](README.md) · Requires M1 · A01, A07, C05, H08

## Implementation

1. Preserve strict file, size and SHA-256 validation for the current message. Give its up to four images and 24 MiB priority. On every explicit send, including text-only follow-ups, automatically select up to four additional images totaling at most 24 MiB from completed exchanges in the selected chat window. Respect the combined model budget and provider limits.
2. Allocate historical capacity newest first. Retain the original image order within each turn. Count deleted, missing, corrupt and over-budget historical images as omitted. Never substitute a different chat's attachment. If evidence is missing, ask for a fresh capture when needed.
3. Encode each historical player message, its images and its reply together, followed by the current message and its images. Identify the original time and configuration. Label old observations as historical. Do not infer that a prior value is still current.

## Acceptance scenarios

The orchestrator decides when to validate. These checks can be grouped with other phases and do not need to run at every phase boundary.

- Assert exact provider input order, omission counts, both size limits, image token costs and selection across more than four historical images. A broken historical image must allow the question through. A broken current image must block submission.
- In the native app, summarize a synthetic screenshot. Ask for an unmentioned price without attaching anything. Verify the answer cites the prior image. On turn three, attach a different price and verify the comparison and chronology.
- Start another chat in the campaign. Inspect the outgoing request to verify that no original message or image crossed the chat boundary. Repeat in another campaign.
