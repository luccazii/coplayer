# Rust module reorganization

Based on #33 at `8575118`. Resume at the first unchecked item. Each extraction checkpoint requires its module tests to pass. Keep the Tauri command names and arguments, serialized fields, storage ownership, lock ordering and runtime epoch checks unchanged.

## Provider

- [x] 1. Move proof image commands and account login into `images.rs` and `auth.rs`.
- [x] 2. Move runtime verification, session startup and shutdown into `runtime.rs`.
- [x] 3. Separate event consumption and test stale events, disconnects and shutdown in `events.rs`.
- [x] 4. Move job preparation, analysis and cancellation into `analysis.rs`. Keep shared completion in `Inner`.

## Platform

- [x] 5. Isolate the native bridge and target selection in `native.rs` and `target.rs`.
- [x] 6. Group capture planning, restoration, storage and cleanup in `capture.rs`.
- [x] 7. Group window setup, panel and icon behavior, screen bounds and focus in `overlay.rs`.
- [x] 8. Extract macOS shortcut registration and dispatch into `shortcuts.rs`.

## Integration

- [x] 9. Check visibility, command registration, formatting, Clippy, tests and both builds.

## Native validation · deferred by request

Resume here with an isolated native build and synthetic campaign. Keep subphase 1.3 open.

- [ ] Verify runtime startup, login, chat progress, cancellation, terminal persistence and shutdown.
- [ ] Check panel and icon visibility, close and reopen behavior, focus return and both global shortcuts.
- [ ] Follow the [capture checklist](plano-refatoracao.md#rust-progress--pr-32) for window and display capture. Include failure paths, overlay restoration and staging cleanup.

## Evidence

- The original 48 Rust tests passed before extraction. Provider checks passed after each step (16 tests for steps 1–2 and 18 for steps 3–4). The new tests inject a disconnect from an old and a current session, and a rejected tool request followed by an account update. All 10 platform tests passed after each of steps 5–8.
- Compared with `8575118`, the handler list retains all 39 names in order. All 24 provider and platform command signatures match. Only the Rust paths in the registration changed.
- `npm run check:rust`, `npm run test:rust` (50 tests), `npm run build` and `node --test scripts/test-markdown.mjs scripts/test-overlay.mjs` (30 tests) passed. These checks do not exercise live subscription or device behavior.
- `npm run build:desktop` passed. Bundle verification checked the ad hoc signature, ARM64 executables, macOS 14 minimum and the pinned runtime 0.159.3. The application was not launched.
