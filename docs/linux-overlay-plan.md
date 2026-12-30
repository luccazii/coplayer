# Linux overlay integration and Legion Go S validation

This is the overlay work for subphase 0.4 and [issue #16](https://github.com/luccazii/coplayer/issues/16). The first deliverable is the existing Coplayer compact panel over a running Victoria 3 session in SteamOS Desktop Mode, with reliable input, focus return and isolated game-window capture. Gaming Mode is an on-device feasibility check with its own result. The visual reference is the [approved compact overlay](interface-reference.md).

## What transfers from PR #3

[PR #3](https://github.com/luccazii/coplayer/pull/3) is a draft at `568fcac`, based on `25f2667`. The reviewed `main` is `a41a78d`, 171 commits ahead of that common ancestor. A trial merge conflicts in `src-tauri/src/platform/mod.rs`, `src/App.vue`, `src/components/PlatformProof.vue`, `Cargo.lock`, `README.md` and the Legion guide. The old proof UI was deleted on `main`. The PR reported successful capture, icon, hotkey and focus checks with a synthetic XWayland window in KDE Desktop Mode.

| PR #3 material | Integration decision |
| --- | --- |
| `platform/linux.rs` window enumeration using `_NET_CLIENT_LIST`, geometry, `WM_CLASS` and `_NET_WM_PID` | Port into a Linux-only module behind `platform/native.rs`. Validate the live window ID and PID, filter Coplayer's own surfaces, and feed the current target selection path with the active window and known Victoria 3 matchers. |
| Isolated XComposite pixmap, RGB decoding, bounds checks and PNG output | Reuse the image path and byte-order tests. Keep `capture.rs` responsible for the draft destination, staging, common image limits and restoration. Test fresh frames from Victoria 3 because the prototype used a synthetic window. |
| `_NET_ACTIVE_WINDOW` activation request and bounded confirmation loop | Reuse the request and confirmation for the exact X11 window. The prototype requires both window ID and PID, while the current activation request carries a PID. Track the previous eligible X11 window before Coplayer takes focus and pass its identity, including when it differs from the capture target. |
| `Ctrl+Shift+Space` and `Ctrl+Shift+9` prototype bindings | Reuse the defaults through the current `shortcuts.rs`, including its dispatch, error reporting and capture shortcut persistence. Check registration and actual delivery while Victoria 3 owns focus. The underlying Linux hotkey implementation supports X11. [Global Hotkey platform support](https://github.com/tauri-apps/global-hotkey#platforms-supported) |
| X11 launcher setting and read-only session diagnostic | Reuse the diagnostic, with launch mode and X11 connectivity recorded. Test `GDK_BACKEND=x11` scoped to Coplayer before adopting it for the package. It selects a toolkit backend and still requires a session where Coplayer can reach the relevant game window. Retain extract-and-run AppImage packaging and check the host browser login path if launcher environment handling changes. |
| Proof panel, icon builder and wrapper build script | Use `CompactOverlay.vue`, `FloatingIcon.vue`, `platform/overlay.rs` and the existing Linux package workflow from `main`. The old proof added an always-on-top icon and panel toggling. The transparent game overlay has to be wired into today's `main` surface. |

## Integration checklist

### 1. Establish a test branch and probe the device

- [ ] Create an isolated implementation branch from the current `origin/main`. Keep PR #3 as the historical native proof. Prepare a new draft PR referencing #3 and #16 once the first port is ready. Preserve the existing app, campaign and provider contracts from `main`.
- [ ] On the Legion, record the installed package, SteamOS build, game build, window mode, display scale and input devices. In KDE Desktop Mode, launch Victoria 3 and run the read-only session diagnostic. Confirm whether the real game exposes a selectable X11/XWayland window from Coplayer's session. Check Gaming Mode early with the same diagnostic from the Steam launch environment, using temporary launcher output if needed, and capture the result independently.

### 2. Make the panel work over Victoria 3

- [ ] Wire the Linux adapter into the native dispatch and current `target.rs`. Start with a verified manual game-window selection and connect automatic selection through the current Victoria 3 preset, keeping manual overrides and target invalidation on campaign changes. Return enough window identity to restore focus to the exact prior surface. Check that the game remains the target after opening the overlay and that re-created windows are revalidated.
- [ ] Build the `main` surface as the existing borderless, transparent, above-game panel on the supported Linux session. Use the game display's geometry and scale when placing the panel. Identify the overlay in the native window URL so Vue selects the transparent backdrop at first render, independently of application metadata and locale requests. Keep a usable regular app window for sessions where the integration is unavailable. Treat a visible game behind the chat as the first native acceptance checkpoint. [Tauri window builder](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindowBuilder.html)
- [ ] Connect the current floating icon and `Ctrl+Shift+Space` to the same panel lifecycle. Confirm that the icon can be moved or hidden, and that `Escape` dismisses the active layer before returning control to the game. When the compositor refuses the return, keep the app reachable and surface the error. Protect the overlay from key repeats, stale targets and overlapping show, hide and capture requests using the existing operation guard.
- [ ] Confirm keyboard and pointer focus in the panel and input isolation during interaction. After dismissal, verify that Victoria 3 owns input again and the simulation kept running. Keep window operations on the Tauri event loop where required and X11 replies or focus waits off the UI thread.

### 3. Connect clean capture to the current chat

- [ ] Feed isolated `window` capture into `chat_capture` for the camera button and into the current dispatch for `Ctrl+Shift+9`. Use the originating campaign, chat and draft generation. Preserve temporary surface restoration, image limits, cleanup, attachment previews and explicit send. Expose the selected window and capture readiness in the existing PT-BR controls.
- [ ] Determine capture readiness from a usable X11 path and the selected live target. The prototype's `status` and `permission` handlers treated a connection as readiness. Report the real operation failure when Composite, the target or its pixel format is unavailable. Keep monitor capture unavailable for this adapter in both UI and Rust. Live MCP capture is tracked separately.
- [ ] Add Linux regression coverage for pixel decoding, target/focus request identity, monitor-mode rejection and capture failure recovery as applicable. Update the synthetic fixture to assert expected pixels from the selected window and verify that switching drafts during a capture never transfers the attachment to the newly selected chat.

### 4. Build and test one artifact

- [ ] Run `npm run build`, `npm run check:rust`, `npm run test:rust`, and `npm run test:overlay` where the UI contract changed. Use `npm run build:desktop:linux` in Linux CI and verify the runtime, package and checksums. Check macOS and Windows with `/ci` on the implementation PR, including `npm run build:desktop` for the macOS bundle. Use `/ci-linux` for Linux-only iterations if another build is needed.
- [ ] Use the verified Linux AppImage from the exact PR commit on the Legion. Keep the tag, commit and archive SHA-256 in the test record. Install in a separate directory and use a test profile and campaign. Confirm the actual app data path before launching the test profile and keep device evidence and captures in ignored local paths.
- [ ] Apply the device acceptance below. Once Desktop Mode passes and the Gaming Mode result is recorded, review the implementation PR for `main` with the verified session scope. If Gaming Mode is blocked, keep the proven scope explicit and track the compositor work in #16. Publishing a new preview is a separate release action after merge.

## Device acceptance on the Legion Go S

### Desktop Mode

1. Open the test AppImage and start a Victoria 3 test game in windowed mode. Use a running, unpaused save and keep the in-game date visible. Select the Victoria 3 window manually once, then test automatic selection with the correct campaign active.
2. While Victoria 3 is in front, use `Ctrl+Shift+Space` and check that the existing compact overlay appears above the game with the map visible around it. Type into the composer, open `F1` and `F2`, and interact with the panel. Verify that these inputs do not trigger game controls. Close it with `Escape`, repeat with the global shortcut and floating icon, and confirm immediate game input and continued game time. Move and hide the icon, then restore it through Settings. Repeat roughly ten open-and-close cycles and then check borderless mode if Victoria 3 offers it in this setup. This is O01 evidence per game window mode.
3. Capture once with the camera while the panel is visible and once with `Ctrl+Shift+9` while the game is focused. Change an in-game view or advance the date between the two captures to check freshness. Both previews must show the selected game's current view with the Coplayer panel and icon excluded. Confirm the panel comes back and the attachments belong to the active chat. Switch chats, return, remove one image and verify the remaining local draft. This covers O02–O03.
4. Send a separate two-image test explicitly through the ChatGPT subscription and record the completed reply and provider. Close and reopen the test app to confirm campaign, chat and retained images recover. Track provider or persistence issues beside the overlay result so each capability has a concrete outcome.
5. Change or close the target window during a repeat check. Verify a clear error, retained draft and a reachable Coplayer panel. Verify that the capture-failure path leaves other application windows and the game focus usable.

### Gaming Mode

1. Start the same AppImage through Steam and verify standalone launch. With Victoria 3 running, record the launch path and whether Coplayer can see the game's X11 window from that session. Check the visible panel with Victoria 3 remaining on-screen throughout opening and interaction.
2. Test keyboard and touch, then map the proven shortcuts through Steam Input for the controller. Open the virtual keyboard in the composer, type and dismiss it. Verify panel visibility, input isolation, game focus return and continuous game time. Check isolated capture separately from display and input.
3. If the game and app are visible to the same X server but panel stacking or focus fails, use a separate experiment to check the installed Gamescope build's external-overlay path. Treat display, interactive focus and capture as independent outcomes. The upstream X11 property `GAMESCOPE_EXTERNAL_OVERLAY` is a lead for that experiment. [Gamescope external application overlay discussion](https://github.com/ValveSoftware/gamescope/issues/288)
4. If the game is on an inaccessible surface or window capture fails, record the exact session boundary or failing operation and the reproducible error. Later Wayland capture can evaluate the portal's offered `WINDOW` source, which addresses capture. Overlay stacking and input still require a compositor-specific result. [ScreenCast portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html)

### Test record and merge criteria

| Record | Required detail |
| --- | --- |
| Setup | Legion model, SteamOS version, Desktop or Gaming Mode, display backend, game version and window mode, scale, input/mapping, test package commit and checksum. |
| Result by capability | Panel above live game, active input within panel, return to game, continuous simulation, icon and shortcuts, clean fresh captures, controller and virtual keyboard. Mark each passed, failed, blocked or pending and record the steps and visible error for failures. |
| Desktop integration gate | Clean package verification and cross-platform checks, plus Desktop Mode proof of O01–O03 on the Legion. Keep any untested game window mode explicitly pending. |
| Gaming Mode and T05 | Record device viability or reproducible impediments for overlay, capture, focus and controller. Claim support only for capabilities that passed on the tested session. Keep T05 open until its evidence has been reviewed. |
