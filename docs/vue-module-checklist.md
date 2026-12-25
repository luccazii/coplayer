# Vue overlay reorganization · PR #33

Resume at the first open item. Each extraction must pass frontend type checks and the mounted overlay suite. Keep one workspace, one polling cycle and one owner for global shortcuts. Preserve the existing layout, IPC payloads and pt-BR strings.

- [x] Incorporate #34 into the #33 branch (`555ef81`). [Rust module checklist](rust-module-checklist.md).
- [x] 1. Characterize keyboard navigation, draft persistence, preview dismissal and panel behavior.
- [x] 2. Group components by responsibility and move the workspace composable. Update imports and the test entry.
- [x] 3. Separate shared overlay styles from scoped component rules.
- [x] 4. Extract the conversation and campaign panels.
- [x] 5. Separate the response card and conversation history with streaming scroll behavior.
- [x] 6. Extract the composer and attachment preview.
- [x] 7. Isolate navigation, provider updates and capture lifecycle in composables.
- [x] 8. Split subscription and capture settings while retaining dialog ownership.
- [x] 9. Run all automated tests and builds against the combined changes.

## Native acceptance · deferred by request

- [ ] Inspect panel layout, focus, F1/F2, Escape, dialog dismissal and streaming scroll on device.
- [ ] Check workspace recovery, subscription and capture using the [pending native scenarios](rust-module-checklist.md#native-validation--deferred-by-request).

## Automated evidence

- Frontend type checks and the mounted overlay suite passed after each extraction. The suite grew from 23 to 28 tests, including model selection, capture target identity and the display privacy warning.
- The combined branch passed `npm run build`, `npm run check:rust`, `npm run test:rust` (50 tests), `npm run test:overlay` (28 tests) and `node --test scripts/test-markdown.mjs` (7 tests).
- `npm run build:desktop` verified the ad hoc signature, macOS 14 minimum, ARM64 executables and runtime 0.159.3. The app was not launched. Resume with native acceptance above.
