# Voice-first MCP and automatic campaign updates

The player can resume a Victoria 3 campaign in ChatGPT Voice, make decisions while playing, then continue in Claude Voice or Coplayer chat. The durable record belongs to the campaign. External clients handle speech and reasoning. Coplayer receives only tool calls and explicitly supplied content. It cannot hear a conversation, guarantee that a client calls a tool, or recover a private transcript.

## Implementation checklist

The implementing LLM owns sequencing, validation timing and the handoff. The player's LLM is the external assistant that proposes changes at runtime. Tool names below are proposed contracts. Reuse existing tools where they already satisfy the contract.

| Phase | Priority | Depends on | Delivered | Accepted |
| --- | --- | --- | --- | --- |
| [01 Desktop voice trial](#01-desktop-voice-trial) | P0 | Existing MCP | [x] macOS trial closed | [ ] deferred |
| [02 Automatic campaign updates](#02-automatic-campaign-updates) | P0 | Existing memory rules | [x] implemented | [ ] voice trials deferred |
| [03 On-demand capture](#03-on-demand-capture) | P0 | Existing capture and MCP reads | [x] implemented | [ ] |
| [04 Sessions and provider handoff](#04-sessions-and-provider-handoff) | P0 | 02, 03 for visual handoff | [x] closed | [x] ChatGPT macOS flow, handoff deferred |
| [05 Campaign conversations](#05-campaign-conversations) | P0 | 02, 04 for session routing | [x] closed | [x] ChatGPT macOS flow, Claude deferred |
| [06 External images](#06-external-images) | P1 | 03, 05 | [x] closed | [x] direct ChatGPT macOS flow, picker deferred |
| [07 History and comparisons](#07-history-and-comparisons) | P1 | 02, 03 | [x] closed | [x] ChatGPT macOS and synthetic comparison |
| [08 Strategy and overlay](#08-strategy-and-overlay) | P1 | 04, 05, 07 | [x] closed | [x] ChatGPT macOS, cross-client handoff deferred |

### Working agreement

- Start with [the implementation plan](implementation-plan.md), the current branch's AGENTS.md and README, [product decisions](product-decisions.md), [acceptance criteria](acceptance-criteria.md) and the [memory plan](campaign-memory/README.md). Inspect current Rust MCP, storage, capture and Vue settings before adding contracts. Keep domain policy and SQLite transactions in Rust, platform bridges separate and UI in pt-BR.
- Work in dependency order within the authorized scope. Try 01 early. If a client, device or account is unavailable, record the exact gap and continue independent work. Use text MCP or manual capture where useful and label that evidence separately.
- **No validation run is required at each phase boundary.** The implementing LLM may group checks across phases, run targeted checks early for risky changes or defer checks with a reason. Cover migrations, permissions, isolation, retries and native integration when affected. Group repository-required builds, Rust checks, relevant tests and desktop checks according to scope. A build, browser preview or simulated client cannot establish native or voice acceptance.
- On handoff, update the table and record decisions, evidence, outstanding checks and the next concrete step in the main implementation plan. Mark delivery separately from acceptance. Only mark accepted after the relevant criteria pass. Keep private data and real screenshots out of version control.

## Target voice flow

| Player says | Expected behavior |
| --- | --- |
| “Vamos continuar minha campanha do Brasil.” | Resolve the campaign, ask only if ambiguous, resume and give a short briefing with the last known game date. |
| “Quero industrializar o país e evitar guerras.” | Propose the goal and constraint during this turn without a save command. Continue the conversation without narrating routine writes. |
| “Olha minha economia.” | Capture the authorized game window once, answer with the main action first and submit supported observations. |
| “E se eu importar ferro?” | Discuss a possibility. Ask the player to open the market if needed. |
| “Pronto.” | If a requested view is pending, capture it once and continue the same analysis. Otherwise clarify before capturing. |
| “Decidi importar. Deixa o plano no chat de economia.” | Record the decision and append the plan to the selected conversation. Do not claim execution. |
| “Fiz a mudança. Melhorou?” | Record the reported action, request current evidence and compare it with the earlier observation. |
| “Vou parar por hoje.” | Reconcile missing updates, save the summary and outstanding actions, then close the session after acknowledgment. |
| Next day, another client asks “Onde paramos?” | Read the same committed campaign state, identify stale evidence and resume without the original transcript. |

## 01 Desktop voice trial

- [ ] Use an isolated profile, two synthetic campaigns, a conversation and a saved image with a recognizable test value. Leave one campaign without images. Configure each installed desktop client from **Configurações do overlay → MCP local**. Start with macOS, then repeat on Windows.
- [ ] Establish a text baseline, then speak in pt-BR with the game focused. Exercise discovery, campaign selection, context, image interpretation, same-connection memory submission and optional rules retrieval. Interrupt, follow up and reconnect. Record authorization prompts, focus changes, latency and which calls actually reached Rust.
- [ ] Track ChatGPT/macOS, Claude/macOS, ChatGPT/Windows and Claude/Windows independently. Record client version, mode, date, result per capability, blocker and fallback. See the [trial record](implementation-plan.md#local-mcp-voice-and-campaign-memory-plan) for current evidence.

**Acceptance.** For each claimed configuration, a real voice turn retrieves the right synthetic value and a follow-up persists a supported proposal visible in Coplayer. Report unsupported or untested paths explicitly. A text-only result leaves voice acceptance open.

## 02 Automatic campaign updates

- [x] Return `campaignId` and `memoryRevision` in `campaign_context` so clients can identify the memory snapshot they read.
- [x] Use one opt-in switch for both conversational and capture proposals. Save immediately and retain conflict review. Preserve the existing sharing option and offer active-campaign-only scope. Enforce permissions in Rust on every operation. Bind writes to an explicit campaign and revision even before sessions exist. Reject stale or out-of-scope writes instead of silently switching campaigns.
- [x] Teach both clients through server instructions, tool descriptions and editable client prompts to extract durable changes during each relevant turn. Keep setup instructions separate from runtime behavior. Batch compatible changes in `update_campaign_memory` without waiting for “save”. Preserve user prompt edits.
- [x] Accept typed changes with operation, stable target, value, source, evidence reference where applicable, optional game date and request ID. Support add, edit, defer, complete, cancel and supersede. Store provenance, recording time, prior version and a reversible change history. Treat external context as attributed input. Never require a screenshot for a player statement.
- [x] Keep visual claims on `propose_capture_memory` with the exact capture read on this connection. Reuse the existing classifier, confirmation queue, receipts and notifications. Reject attempts to submit visual evidence through the conversational route. Apply validated changes transactionally. Return per-item applied, pending or rejected outcomes, revision and a replay-safe receipt. Refresh on version conflicts. Never announce success before acknowledgment.
- [x] Ask a short clarification for conflicts. Allow reported verbal clarification for permitted changes, accept explicit voice approval for country, game date, version and active DLCs, and preserve product confirmation rules for measurable targets and priority exceptions. A client-reported answer is not authenticated audio. Allow review and undo from Coplayer.

| Spoken meaning | Durable interpretation |
| --- | --- |
| A stated objective, priority, constraint or preference | Record the player's intent with its source. |
| “Vou construir duas minas” / “Construí duas minas” | Planned action / reported completion. Keep the distinction from observed results. |
| A question, hypothetical scenario or assistant inference | Never promote to fact or decision. Keep a useful hypothesis explicitly labeled. |
| An assistant recommendation | Keep separate from a player decision until accepted. |
| A reported event, law or economic value | Attribute to the player. Preserve dates, uncertainty and possible staleness. |
| A reversal or exception | Clarify scope, supersede or cancel the affected item and retain its history. |

**Acceptance.** In the empty campaign, a normal turn adds a goal and constraint without a save command. A hypothetical war changes neither. A declared exception preserves the original constraint after clarification. Exercise missing calls, duplicate retries after restart, concurrent edits, denied writes, undo and campaign switches. Check actual client behavior separately from server correctness.

### Runtime contract and remaining trial

1. Read `campaign_context`. Check `memoryPolicy.automatic` and the active campaign. When disabled, read only. Use the returned `campaignId`, `configuration.id` as `configurationId` and `memoryRevision` with a new `requestId`. Reuse that ID only for an identical retry. A replay returns the original receipt even if the player later undid the change.
2. Send up to 32 updates. Each includes a stable key, category, operation, label, typed value, attributed statement, source and certainty. Keep priority values as lists. Specify the metric and deadline for measurable targets. The agent must not submit a visual observation as a statement. Rust validates declared evidence and cannot independently verify what the player said.
3. Inspect each outcome. Applied and pending changes can advance the revision individually. A hypothetical or mismatched target can be rejected independently. Invalid payloads, duplicate targets, stale revisions, wrong campaigns and permission errors abort the batch. Refresh after a conflict. Read `pendingConfirmations` in the latest context. For one relevant `canResolveByVoice` item, explain the proposed value and ask a direct question. Wait for a separate explicit response before calling `resolve_campaign_confirmation` with `campaignId`, `confirmationId`, `memoryRevision` and `decision` (`confirm` or `dismiss`). Never infer consent from the initial request. Refresh and ask again after a stale revision. The app remains available for every item and is required for `manualOnly` entries.
4. For each desktop client, reconnect, enable automatic updates on a synthetic campaign with no images and say “Quero industrializar o Brasil e evitar guerras.” Check for two saved changes without prompting the agent to save. Follow with “E se eu invadir o Paraguai?” and check for no new fact. Clarify a one-time exception and verify that the original constraint remains. Compare tool calls, receipts and stored state. Record missing calls separately from refused proposals.

### Confirming game context

- Submit country and in-game date as separate text changes through `update_campaign_memory` with categories `country` and `in_game_date`. Both require review. Use the same pending ID for a previously proposed country.
- For a game version or active DLC change, call `propose_campaign_configuration` with the current campaign ID, configuration ID and memory revision plus `gameVersion`, `activeDlcs` or both. Supply the complete active list when changing DLCs. Ownership alone is insufficient. Read back the resulting version and all active DLCs, explicitly stating when none are active.
- Wait for a separate answer before calling `resolve_campaign_confirmation`. Refresh after each resolution. If `requiresRefresh` is true, offer to dismiss the outdated proposal and re-propose with the new configuration. Never accept a blanket answer for several pending items.
- On confirmation, use the existing configuration validator, preserve the prior configuration and flag affected records for reevaluation. A refusal leaves the configuration unchanged. Restore a previous setup by proposing its values again.

### Phase 02 voice follow-up

- [x] Return voice eligibility per pending item and reuse the same transactional confirmation and dismissal path as local review. Require automatic updates and the selected campaign. Allow country, game date, version and active DLCs by voice. Keep destructive operations, privacy and security controls outside MCP. Refuse stale writes and allow dismissal followed by a new proposal.
- [x] Supply `captureGuidance` alongside freshness and the latest saved capture ID. For Victoria 3, suggest the relevant overview, budget, construction, market, military or politics view. Let the player describe the situation instead. On “pronto”, compare the refreshed campaign capture IDs with those available before the request. Never treat readiness as consent.
- [ ] Verify both desktop clients ask about one strategic change at a time, confirm country and date independently and read back configuration changes, distinguish a refusal from consent and request an appropriate screenshot without reusing an old one.

## 03 On-demand capture

- [x] Add `capture_game_screen` using the native capture path. Require an explicit player request or continuation of a pending request, revocable permission and a bound game window. Support a revocable grant before session management exists. Hide the overlay, preserve focus, indicate capture and fail safely when the window is unavailable. Never fall back to the full desktop.
- [x] Return the image, ID, source and timestamp together and register the read on that connection. Default to a fresh capture for current-state questions. Label any explicitly reused image. Only propose observable facts. Keep the manual shortcut available.

**Trial.** In General settings select the game window, then enable **Permitir captura por voz** under MCP local. Reconnect the client. Ask how much military expansion the budget supports without giving any values. Expect an offer to capture the budget. Open it and say “pronto”. The client should call `capture_game_screen` once with the active campaign ID and `requested_view_ready`. Repeat for the military panel and check for a different capture ID. A direct request uses `player_request`. The client attests intent. The server checks the grant, window and campaign. Switch off capture and request another image. Confirm the client explains the manual options and no image is created.

**Acceptance.** In Victoria 3, verify the two-view “Pronto” flow, clean images, unchanged focus, revocation and missing-window recovery on each supported platform. Confirm a reconnect requires a new read before proposing visual changes. No continuous screen monitoring.

## 04 Sessions and provider handoff

- [x] Implement `start_game_session`, `get_session_briefing` and `end_game_session`. A play session can span MCP connections and reference existing campaign chats. Persist the selected campaign, default conversation and last committed revision. Recheck permissions after reconnect and expire session grants on close.
- [x] Return a bounded briefing in one call with game, version, DLCs, last known game date, goals, priorities, strategy, recent decisions, outstanding actions, evidence age and available capabilities. Fetch details only when needed.
- [x] On explicit close, reconcile only missing durable changes from available context using the same validation rules. Store a summary, outcomes and next actions. If interrupted, resume from committed state and identify any missing summary. Do not infer that a disconnected client finished saving.

**Desktop trial.** Enable automatic updates for the selected test campaign. Ask ChatGPT to start a session and save one distinctive decision. Verify the receipt. Leave without closing, then ask Claude to resume and identify the same decision and unfinished session. Explicitly stop with one next action. Ask internal chat to report that action, then resume in ChatGPT and check the previous report. Repeat in reverse. Check that capture permission expired and that changing campaigns exposes no other report.

**Acceptance.** Resume across restart and switch from ChatGPT to Claude and internal chat. Verify the same acknowledged decisions, no duplicate summary, no foreign campaign data and no invented transcript. Record each real provider direction tested.

**Trial result.** The ChatGPT macOS trial covered start, automatic decision updates, confirmation and explicit close. The same session advanced from revision 10 to 13. The closing report contained the strategy, two outcomes and a next action. No session remained open. Cross-client voice handoff was deferred by the player. Internal chat recall and Windows trials remain unverified.

## 05 Campaign conversations

- [x] Provide `list_conversations`, paginated `get_conversation_history` and `append_conversation_message`. Resolve the selected chat within the campaign, disambiguate duplicate names and preserve drafts.
- [x] Attribute notes, summaries, external answers and questions. Appending content must never invoke an internal provider. Keep an explicit request for a new answer separate. Deduplicate retries and refresh the native chat.

**Trial.** Keep a draft in the economy chat. Ask the external assistant to leave a short plan there and inspect the history with the draft still present. Check the author, content type and absence of an internal answer. Restart, then request the previous plan by conversation name. Use the returned IDs to distinguish same-title chats. Read older pages using the last response’s nextBeforeMessageId.

**Acceptance.** Append a strategy to the economy chat, recover it after restart and verify ordering, pagination, authorship, no unsolicited generation and rejection of mismatched campaign/chat IDs.

**Trial result.** ChatGPT/Codex appended the strategy once and retrieved its specific construction thresholds in a fresh conversation. The original client reported “other”. New connections recognize known MCP client names and retain the explicit player author. Existing history is preserved. Claude handoff and live verification of the new label remain pending.

## 06 External images

- [x] Add `import_capture` for explicitly supplied image bytes or a player-selected import via Coplayer when client attachments are unavailable. Validate type, size and decoding. Avoid arbitrary path reads. Attach to the intended campaign and conversation.
- [x] Preserve external origin, known original time and import time separately. Reuse the existing read and evidence path before accepting observations.

**Trial.** Use a distinct synthetic screenshot and ask the client to save it in a named conversation. Resolve IDs through list_conversations. Send source attachment with raw base64 or source picker with no data. Never pass paths. Reuse the same requestId on retry. Read the returned captureId and compare the marker and values. Reopen the app and inspect the chat attachment. Verify that originalAtMs stays unknown unless supplied. Record whether the assistant forwarded bytes or used the local picker.

**Acceptance.** Import the original trial's equivalent synthetic PNG into a campaign with no captures. Verify attribution after restart, replay safety, invalid input handling and isolation. Record attachment support separately for each client.

**Trial result.** ChatGPT/Codex forwarded the original synthetic PNG as an attachment on macOS. The stored hash matched the original, the active economy conversation recorded Codex as author, and four observations referenced the same image with no pending changes. Picker, Claude and Windows trials remain open.

## 07 History and comparisons

- [x] Provide `get_campaign_timeline` and `get_comparison_context` over versioned observations, decisions, their reasons and outcomes. Keep in-game dates separate from wall-clock timestamps. Retrieve only relevant evidence.
- [x] Match comparable metrics, units and periods. Identify missing or outdated observations and avoid attributing causality from timing alone.

**Trial.** Ask for changes since the prior financial snapshot. With one observation, expect a missing baseline. Supply two dated prices with the same key and unit and ask for the difference. Check both game dates, stale flags and absence of inferred causes. Ask for the previous priority order and compare it with the current one.

**Acceptance.** Compare two dated iron prices, recover the earlier strategy after a revision and explain when a missing baseline prevents comparison.

**Phase 07 closure.** ChatGPT recovered the previous and current political priorities, the change in military strategy and the time-limited restriction on wars. It distinguished a proposed economic plan from approved decisions. With a single undated test image, it reported all four financial values and declined to infer a trend. The two-date comparison was verified in Rust with iron prices of 40 and 30, a 25% decrease.

## 08 Strategy and overlay

- [x] Add `get_strategy_plan` and `update_strategy_plan` for ordered actions, priorities and evidence-backed or player-reported progress. Preserve previous versions and unresolved tasks.
- [x] Allow `show_overlay_content` to display approved structured plans, comparisons or priorities on request. Keep chat at the bottom and side panels hidden by default. Show verified capture or save status only. A connection cannot indicate microphone activity.
- [x] Offer concise advisor, teacher and strategist preferences. Lead with the recommendation, normally limit speech to three actions, and leave detailed tables in Coplayer. Keep speech synthesis, microphone handling, unsolicited alerts and game control outside this plan.

**Trial.** Ask for a three-step plan, approve saving it and request it on screen. Dismiss the card with Escape. Report completing the first action by voice. Check the prior version, then resume in another client and confirm only remaining steps are suggested. Request teacher mode and verify the next briefing. Retry an older version and verify that the committed plan is intact.

**Acceptance.** Request a plan by voice, review it in the native overlay, mark one action complete and resume with the remaining actions in another client. Confirm focus, panel dismissal and recovery after failed writes.

**Phase 08 closure.** The player confirmed that ChatGPT displayed a five-action plan on the macOS overlay. SQLite retained version 1 with five pending actions and version 2 with the first completed, the second in progress and the remaining three unchanged. Both versions preserved the strategist preference, task IDs and priority order. The player then confirmed that a new ChatGPT conversation retrieved and displayed the updated plan. Cross-client handoff, focus during gameplay and Windows remain separate follow-up checks.

## Measurement and handoff

Track local context, briefing and image preparation times separately from client and model latency. Initial targets are under 100 ms for context, 200 ms for briefing and 800 ms for capture preparation. Aim for one tool call before a simple answer and one or two for visual analysis. Record actual measurements before claiming performance.

For each implementation handoff, record the phase, delivered scope, decisions, checks run and results, deferred checks with reasons, platform/client evidence and next action. For automatic updates, compare expected changes with actual tool calls and stored outcomes. Distinguish missed proposals, rejected updates and incorrect writes.
