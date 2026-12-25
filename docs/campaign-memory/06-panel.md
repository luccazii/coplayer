# M6. Show and correct campaign memory

[Phase index](README.md) · Requires M5 · H04, H05, C06, C07, A07

## Implementation

1. For 2.3, keep conversations on the left and the compact campaign panel on the right. Preserve the game version, DLCs, settings and existing overlay behavior. Show the main objective, player-ordered priorities, known situation and relevant game indicators when available. Do not populate missing facts with examples.
2. Open a dedicated summary view through “Ver memória completa”. Include decisions, pending questions, provenance, historical observations, freshness and confirmations. Keep labels in Brazilian Portuguese. Refresh only the originating campaign after a committed update, even if the visible chat changed.
3. For 2.4, allow players to correct a value without a new screenshot. Link the replacement to the original, mark the old record corrected and identify the player as the new source. Update the compact view and future requests consistently. Keep historical values available for review.
4. Reevaluate affected guidance after version or DLC changes. Preserve the original configuration and flag stale advice. Follow the existing new-campaign rule when returning to an earlier save.

## Acceptance scenarios

The orchestrator decides when to validate. These checks can be grouped with other phases and do not need to run at every phase boundary.

- In the native overlay, send a synthetic screenshot and a stated objective. Confirm that the summary changes only after success, details show the right evidence, and opening or closing them preserves chat and game focus behavior.
- Correct a value, restart and ask about it from another chat in the campaign. Verify the corrected value, attribution, historical link and absence of raw cross-chat attachments.
- Check empty, long and stale fields, pending confirmations, failed updates and a campaign switch during analysis. Verify that unrelated campaigns stay unchanged.
