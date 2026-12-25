# Coplayer refactoring plan

This proposal for PR #32 is based on static inspection of `34298c2`. The risks below still need to be reproduced, and the tests and acceptance criteria describe future changes. The [subphase statuses](implementation-plan.md) still apply.

Follow the [Vue/TypeScript](../.agents/skills/coplayer-vue-style/SKILL.md) and [Rust](../.agents/skills/coplayer-rust-style/SKILL.md) guidance. Start with data loss and concurrency risks. For each risk, characterize the current behavior and compare it with the [local core contracts](core-contracts.md). If behavior diverges from the contract, fix it with a regression test in a separate change. Extract code afterward in small, behavior-preserving diffs.

## 1. Characterize overlay risks

The existing frontend coverage centers on the [Markdown tests](../scripts/test-markdown.mjs). Start with focused tests using `node --test`, controllable promises, fake timers, and local IPC stubs. If the behavior depends on mounting Vue, test the component with the minimum support it needs. Exercise the component's actual flow so the test covers the logic used in production.

### 1A. Preserve drafts when creating a campaign

**High risk.** In [CompactOverlay](../src/components/CompactOverlay.vue), `switchCampaign` and `switchChat` await `saveDraft`. “Nova campanha” opens the dialog directly. In [CreateCampaignDialog](../src/components/CreateCampaignDialog.vue), `submit` calls `campaignCreate`. In the [storage layer](../src-tauri/src/storage/campaigns.rs), `create_campaign` updates `local_selection` within the transaction. Then `onCampaignCreated` applies the new workspace. Unsaved text may be lost when the new workspace replaces the current one.

**Proposed acceptance.** Edit chat A, create a campaign, and return to chat A. The draft text should reappear. With a modified draft, verify that the save with the correct revision finishes before campaign creation starts. Simulate a save failure and a stale revision. Campaign creation should stop, with the current selection and draft text preserved and a visible error. Also cover creating the first campaign, when there is no prior chat.

### 1B. Handle concurrent refreshes

**High risk.** `refreshProviderAndAnalysis` schedules another cycle in `finally`. The [settings dialog](../src/components/OverlaySettingsDialog.vue) also emits `refresh-provider`. A manual refresh during a query may create multiple polling loops or apply responses out of order. Before implementing, compare the separate local branch `feat/auto-connect-runtime` at `03a8f42`. That branch already clears timers. In-flight queries can still return.

**Proposed acceptance.** Trigger manual refreshes during a slow query and verify that a single polling loop remains. Serialize or coalesce requests, or discard stale results if requests can overlap. Reverse the response order where applicable. Switch chats during a query and unmount the component before a response arrives. Late responses must leave newer state and other chats intact, and polling must stay stopped after unmount.

### 1C. Clean up partially registered listeners

**Medium risk.** In `onMounted`, all `await webview.listen(...)` calls in the array must complete before the loop saves the unsubscribe callbacks. If one registration fails, earlier listeners can remain active.

**Proposed acceptance.** Make the second registration fail and unmount while a registration is pending. Save each unsubscribe callback as it arrives and invoke it exactly once for every registered listener, including listeners registered after unmount. After remounting, each event should produce a single effect.

## 2. Simplify the UI by responsibility

Complete the corresponding checks from step 1 first. Review each item separately and preserve the layout, focus behavior, shortcuts, and Brazilian Portuguese messages.

1. **Drafts and selection.** Bring workspace transitions and saves by campaign, chat, and revision together. Preserve the fields and typed `draft` and `saved` variants in the [campaign adapter](../src/lib/campaigns.ts). Compare IPC payloads before and after, including the draft generation, attachments, and source IDs.
2. **Refresh and presentation.** Separate scheduling and response validity from scrolling in the response card and history. During streaming, follow the end only when the player was already near it. Test manual scrolling in both views.
3. **Template.** Name the handlers that combine settings changes with provider refreshes. Share cancellation logic between the card and history using the displayed message IDs. Reuse `captureStatusReady` in `canCaptureNow` and preserve the desktop, destination, and attachment-limit checks. Verify window and display capture with and without permission.

Extract code when a name clarifies a decision or makes lifecycle behavior easier to test. Keep simple expressions inline and use component responsibilities to guide splits.

## 3. Isolate Rust decisions while preserving contracts

This work can proceed independently of step 2 once the affected paths have been characterized. Keep `NewCampaign::validate` with its [type](../src-tauri/src/campaign.rs) and keep simple [commands](../src-tauri/src/commands.rs) such as `get_app_info` direct. Introduce a service layer only when it has a concrete responsibility.

### 3A. Submission, completion, and cancellation

**High risk.**

- In `chat_send`, isolate the choice between `Draft` and `Saved` from the construction of `AnalysisJob`. Keep both inside the reservation in [ProviderState::prepare_job](../src-tauri/src/provider/mod.rs), after the session and model checks. Test the busy case, an invalid model, and an idempotent retry. `Ok(None)` must leave the task unstarted.
- In [Analysis](../src-tauri/src/provider/protocol.rs), consider a method that combines the chat scope and ID checks repeated in `chat_progress` and `cancel`. Preserve the distinction between a proof run and a chat analysis, the session, and the `epoch`. Test a mismatched ID, a duplicate request, a restart, and a late event. `cancelling` remains active until a terminal event confirms the outcome.
- Before changing locks, map acquisition order, waits, and database access in `prepare_job` and `Inner::finish_analysis`. Static inspection leaves the deadlock risk unconfirmed. Use the mapped behavior to decide when locks can be released. Simulate a startup failure, a write failure, and a race between completion and cancellation. Consume the callback once, expose the failure, and ensure that a late result respects the terminal state.

### 3B. Persistence

**High risk.** In [record_message](../src-tauri/src/storage/messages.rs), separate validation, retry detection, and writes while preserving their order. Recognize an identical retry before rejecting a consumed generation. Keep the draft update, message, attachment links, and analysis request when applicable in the same transaction. Review SQL readability and `analysis_context` column mapping in a separate diff, preserving the explicit campaign and chat association.

**Proposed acceptance.** Build on the [storage tests](../src-tauri/src/storage/tests.rs). Cover a retry with different content, a stale generation or revision, an attachment from another chat, and a failure after a partial write. Confirm rollback, history scoped to its source, and recovery of an interrupted request on database reopen without resubmitting it. Repeat the scenarios from step 3A after integrating the changes.

## 4. Independent follow-up work

- **Native capture.** In [platform::capture](../src-tauri/src/platform/mod.rs), consider consolidating the window restoration logic repeated across error paths. Preserve prior visibility, cleanup, and focus restoration. Inspect the native app with button and shortcut, window and display capture, and success and failure. Verify clean captures and check for orphaned files.
- **Markdown.** Change the [renderer](../src/components/MarkdownContent.vue) or [parser](../src/lib/markdown.ts) only when a concrete need arises. Preserve streaming, scrolling, and safe link handling. Verify partial content and unsafe URLs.

## Proposed checks for each change

Run `npm run build`, `npm run check:rust`, `npm run test:rust`, `node --test scripts/test-markdown.mjs`, and any tests specific to the change. Add `npm run build:desktop` for desktop or bootstrap changes. Validate IPC and integration changes in the native app according to the [acceptance criteria](acceptance-criteria.md).

Record evidence and pending checks by scenario during implementation. Real subscription access, capture, overlay behavior, and Gaming Mode require direct validation. Subphase acceptance remains a separate check.
