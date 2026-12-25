# Rust module reorganization

Based on #33 at `2c79273`. Resume at the first unchecked item. Each extraction checkpoint requires its module tests to pass. Keep the Tauri command names and arguments, serialized fields, storage ownership, lock ordering and runtime epoch checks unchanged.

## Provider

- [x] 1. Move proof image commands and account login into images.rs and auth.rs.
- [x] 2. Move runtime verification, session startup and shutdown into runtime.rs.
- [x] 3. Separate event consumption and test stale events, disconnects and shutdown in events.rs.
- [x] 4. Move job preparation, analysis and cancellation into analysis.rs. Keep shared completion in Inner.

## Platform

- [x] 5. Isolate the native bridge and target selection in native.rs and target.rs.
- [ ] 6. Group capture planning, restoration, storage and cleanup in capture.rs.
- [ ] 7. Group window setup, panel and icon behavior, screen bounds and focus in overlay.rs.
- [ ] 8. Extract macOS shortcut registration and dispatch into shortcuts.rs.

## Integration

- [ ] 9. Check visibility, command registration, formatting, Clippy, tests and both builds.
- [ ] Native validation deferred by request. Verify runtime login, chat progress, cancellation, panel and icon, focus, shortcuts and window/display captures on device. Include failure paths, restoration and staging cleanup from the [capture checklist](plano-refatoracao.md). Keep subphase 1.3 open.
