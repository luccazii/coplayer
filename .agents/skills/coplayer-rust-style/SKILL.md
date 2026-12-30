---
name: coplayer-rust-style
description: Guide Rust implementation, refactoring, and review in Coplayer (src-tauri), including methods and functions, Tauri commands, SQLite, provider integration, concurrency, and tests. Use it for requests to apply “my style” to Rust as well. For IPC changes, cover the Rust side. Skip Vue-only or TypeScript-only changes.
---

# Rust in Coplayer

Prioritize idiomatic Rust, local contracts, and the pinned toolchain. Read AGENTS.md, README.md, and the active subphase before editing. Trace the affected code through its callers and tests. Respect the requested scope, preserve unrelated changes, and keep domain rules separate from platform and provider integrations. Write code in English and product documentation and UI messages in Brazilian Portuguese (pt-BR).

## Where behavior belongs

An **action** expresses the caller’s intent and has an observable outcome. When requesting cancellation of a running analysis, the caller may see the `cancelling` state. Completion still requires confirmation from the runtime. Checking whether the request matches the message is an **internal step** of that action.

An action requires no particular structure or layer. Choose where it belongs based on the data that drives the decision and what must remain consistent.

- Use a **method** when an operation belongs to a type or protects its invariants. In `campaign.rs`, `NewCampaign::validate(mut self)` normalizes the input and returns the validated value. In `storage/messages.rs`, methods on `Store` operate on the connection and its transactions.
- Use a **free function** when the arguments suffice and there is no natural receiver, as in `campaign::bounded_text`. Keep related functions in the same module. Pass dependencies directly. Start with private visibility and widen it only as far as callers require.
- Keep **simple Tauri commands** direct. In `commands.rs`, `get_app_info` builds the response and `campaign_workspace` accesses state and delegates the read. Preserve that simplicity.
- Split **complex coordination** into testable parts when it mixes independent decisions, effects, or lifecycles. Extract the smallest part you can verify in isolation. Use a struct for shared state, resources, or invariants and a trait for a useful behavioral contract. Avoid introducing service classes, interfaces, or DTOs by convention.

## Readability and extraction

Leave clear expressions like `analysis.active()` in place. Name a condition, calculation, or intermediate value when the name explains its local meaning. Avoid vague names like `flag` and `temp`. Extract a step into a private function or cohesive method when its name explains a decision, even with a single caller. Reconsider an extraction that merely repeats the expression, requires clones, or obscures a lock’s lifetime.

This simplified example draws on `provider/mod.rs` and `provider/protocol.rs`. The `active` method already exists. Extracting `is_active(analysis)` just to return `analysis.active()` would add indirection without adapting the contract or adding a rule. The proposed `matches_chat_request` method names the combination of scope and ID that selects the target. Check activity and prior cancellation requests separately.

```rust
struct Analysis {
    request_id: String,
    scoped_to_chat: bool,
    status: String,
}

impl Analysis {
    fn active(&self) -> bool {
        matches!(self.status.as_str(), "starting" | "running" | "cancelling")
    }

    fn matches_chat_request(&self, message_id: &str) -> bool {
        self.scoped_to_chat && self.request_id == message_id
    }
}

fn main() {
    let analysis = Analysis {
        request_id: "m1".into(),
        scoped_to_chat: true,
        status: "cancelling".into(),
    };
    assert!(analysis.matches_chat_request("m1"));
    assert!(analysis.active());
    assert!(!analysis.matches_chat_request("m2"));
}
```

Use guards for failures and early exits. Keep `if … else` for expressions or equivalent branches, `let … else` for patterns that exit on mismatch, and `match` for variants. Comment on reasons, invariants, and ordering constraints the code cannot convey. Let rustfmt and Clippy guide style.

### Avoid nested `if` statements

Keep the happy path flat instead of nesting `if` blocks. Reach for Rust's flat control-flow tools before indenting deeper:

- Invert conditions into early-return guards (`return`, `continue`, `break`).
- Use `let ... else` to unwrap `Option`, `Result`, or enum variants and exit on mismatch.
- Propagate errors and absences with `?` or combine small steps with `Option`/`Result` combinators (`and_then`, `map`, `ok_or`).
- Collapse related checks with Rust 2024 `if let` chains (`if cond && let Some(v) = opt`) or `match` on a tuple/enum instead of nested `if` / `if let`.

```rust
// Prefer flat guards over nested `if` blocks:
fn resolve_model<'a>(session: &'a Session, requested: Option<&'a str>) -> Result<&'a str, &'static str> {
    if !session.connected {
        return Err("provider session is not connected");
    }

    let Some(model) = requested.filter(|value| !value.trim().is_empty()) else {
        return Err("model is required");
    };

    Ok(model)
}
```

### Split long functions

When a function grows long or mixes distinct phases (validation, state lookup, transformation, persistence), extract each cohesive phase into a private helper function or method — even if it only has one caller. In Rust, private helpers are zero-cost abstractions that the compiler inlines freely, so extracting for clarity has no runtime penalty.

Follow Rust-specific constraints when extracting:

- Prefer a **free function** taking just the needed fields over a `&mut self` method when the caller needs disjoint field borrows (split borrows).
- Borrow inputs (`&T`, `&str`, `&[T]`) or transfer ownership cleanly; reconsider an extraction that forces `.clone()` solely to satisfy the borrow checker.
- Keep lock lifetimes explicit in the caller: never hide a `MutexGuard` inside a helper in a way that obscures when the lock is released or risks holding a synchronous lock across `.await`.
- Keep tests readable too — extract shared fixture setup into small helpers rather than duplicating long setup blocks.

## Reviewing chat_send in subphase 1.3

**Current flow.** Follow `commands.rs` → `provider/mod.rs` → `storage/messages.rs` and trace the path back to completion. Check cancellation too.

1. `ProviderState::prepare_job` reserves exclusive access and verifies the session and model before invoking the blocking preparation step. The command distinguishes `Draft` from `Saved`. Preserve the single transaction for the message and request, idempotency, attachments, and the originating chat. `Ok(None)` starts no task.
2. `run_job` runs in the background. When an analysis reaches a terminal state, `Inner::finish_analysis` takes the callback with `take()`. `Store::finish_chat_analysis` updates the message only if it is still pending. Preserve handling of startup and persistence failures. Before discarding a task error, identify where it gets recorded.
3. `chat_cancel_analysis` checks the campaign, chat, message, and persisted state. `ProviderState::cancel` distinguishes proof runs from chat requests, checks the session, and prevents duplicate requests. An analysis in `cancelling` is still active. Never record success or final cancellation merely because an interruption was requested.

**If coordination needs to change**, consider isolating the choice between a draft and a saved message in a helper that takes `&mut Store`, the source, and the model. Test it with temporary storage without starting Tauri. Keep the call inside the preparation step while the reservation is held. Avoid moving writes earlier, moving SQL into the provider, or making the domain depend on `AppHandle`.

## Contracts, errors, and concurrency

- Choose types by meaning. Use an enum for alternatives and a struct for data with its own identity or contract. Preserve command names, Serde mappings, error formats, states, and persisted identifiers. Keep protocol conversions at the boundary.
- Propagate recoverable errors with `?`. Use `Option` for expected absence. Distinguish causes with internal types when callers need to respond differently. Preserve the existing `Result<_, String>` where IPC requires it and avoid exposing secrets or local data.
- Prefer borrowing for reads, `&mut` for exclusive mutation, and consuming a value to transfer ownership. Move owned values or clone handles into tasks and callbacks when they must outlive the call.
- Scope the synchronous database lock so it is released before `.await`. Isolate long-running blocking work. For async locks held across an await, check the required exclusivity, acquisition order, and whether completion needs the same lock. Preserve the operation reservation and safeguards against stale session events.

## Verification

Test the observable outcome that could regress. See `storage/tests.rs` for isolation, rollback, and recovery and `provider/protocol.rs` for late events. When changing cancellation, verify that a different ID cannot interrupt the analysis and that late completion cannot overwrite a terminal state. In diffs, verify that new or modified functions avoid nested `if` blocks and split long multi-phase bodies into cohesive helpers (`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -W clippy::too_many_lines` can be used as a diagnostic check). Distinguish proposed tests from those actually run. Follow AGENTS.md for builds, tests, and native inspection. Synthetic tests alone cannot establish subphase acceptance.

For guidance, see [Rust methods](https://doc.rust-lang.org/book/ch05-03-method-syntax.html), [recoverable errors](https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html), [Tauri commands](https://v2.tauri.app/develop/calling-rust/), and [shared state](https://v2.tauri.app/develop/state-management/).
