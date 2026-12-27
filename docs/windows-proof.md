# Windows x86_64 Verification Guide

Target platform: **Windows 10/11 (`x86_64`)**. This build ships a per-user NSIS installer (`Coplayer-Windows-x86_64-setup.exe`) with the pinned `codex.exe` runtime (`0.180.0`), isolated ChatGPT subscription login, native window/display capture, transparent overlay, floating icon, global shortcuts, focus restoration, and Windows Credential Manager support for the optional RAG search token.

## GitHub Actions Build

Workflow: `.github/workflows/windows.yml` (**Windows x86_64 package**). Runs on `windows-latest` using the Node version in `.nvmrc` and the pinned Rust toolchain in `rust-toolchain.toml`.

The workflow runs:
- `npm ci`
- `npm run prepare:runtime` (downloads and SHA-256 verifies `codex-x86_64-pc-windows-msvc.exe.tar.gz`)
- `npm run lint` and `npm run build`
- `npm run check:rust` and `npm run test:rust`
- `npm run build:desktop:windows` (builds NSIS installer with `src-tauri/tauri.windows.conf.json` and runs `scripts/verify-windows-bundle.mjs`)

Like the other repository workflows, it does not run automatically on pushes or pull requests. Trigger it by commenting `/ci` on a pull request (repository owners, members, and collaborators) or via **Actions → Windows x86_64 package → Run workflow** (`workflow_dispatch`).

The uploaded artifact `coplayer-windows-x86_64-<commit>` contains:
- `Coplayer-Windows-x86_64-setup.exe`
- `README.md` (this guide)
- `SHA256SUMS`

### Publishing a GitHub Release

Workflow: `.github/workflows/windows-release.yml` (**Windows x86_64 release**). Trigger it manually via **Actions → Windows x86_64 release → Run workflow** (`workflow_dispatch`) with a tag such as `v0.1.0-windows.1` (defaults to prerelease). It runs all checks and bundle verification before creating the GitHub Release and uploading `Coplayer-Windows-x86_64-setup.exe`, `SHA256SUMS`, and `README.md`.

## Default Windows Shortcuts

- **Toggle overlay:** `Ctrl+Shift+Space`
- **Capture to active chat draft:** `Ctrl+Shift+9`
- **Inside the overlay:** `F1` Conversations, `F2` Campaign, `Esc` dismiss top layer or hide overlay

## On-Device Windows Verification Checklist

CI verifies compilation, unit tests, PE x86_64 headers, and runtime SHA-256/version. It does **not** prove UI rendering, OAuth login, capture, overlay transparency, or game focus restoration. Verify each item on a real Windows 10/11 x86_64 machine before marking Windows support accepted:

1. **Install & launch:** Verify `SHA256SUMS`, run `Coplayer-Windows-x86_64-setup.exe` (unsigned prerelease requires SmartScreen *More info → Run anyway*), confirm per-user installation without admin elevation and WebView2 runtime availability.
2. **Bundled runtime:** Confirm `codex.exe` starts without flashing a console window and passes SHA-256 verification.
3. **Authentication:** Sign in with a ChatGPT subscription — default browser opens via `ShellExecuteW`, OAuth callback completes, and the session persists across app restarts.
4. **Campaign & analysis:** Create a campaign, send a prompt with an image, verify streaming response, cancellation, and SQLite recovery after restart.
5. **Native capture & overlay (Victoria 3 — windowed and borderless fullscreen):**
   - Automatic game window detection (`victoria3`).
   - Clean capture via button and `Ctrl+Shift+9` (no Coplayer overlay or floating icon pixels in the screenshot).
   - Overlay open/close (`Ctrl+Shift+Space`, `Esc`, and *Voltar ao jogo*) restores focus to Victoria 3 without minimizing it.
   - Floating icon can be dragged and toggled without stealing taskbar presence.
   - Multi-monitor and non-100% DPI scaling (e.g. 125% / 150%) positioning check.
6. **Optional RAG token (if used):** Save and remove `COPLAYER_SEARCH_TOKEN` via Windows Credential Manager and verify `COPLAYER_SEARCH_TOKEN` environment variable precedence.
7. **Local MCP:** Open **Configurações do overlay → MCP local** and copy the setup prompt.
   - ChatGPT Desktop: register the local catalog shown in the prompt and enable `coplayer@coplayer-local`.
   - Claude Desktop: add the `coplayer` entry from the prompt to `claude_desktop_config.json` (*Settings → Developer → Edit Config*) and restart Claude Desktop.
   - Confirm that no console window appears when the agent launches `coplayer.exe --mcp-stdio`, that `list_campaigns` and `campaign_context` return synthetic campaign data, and that `read_capture` returns a saved image.
   - Quit Coplayer and confirm that the agent reports that Coplayer is not running. Reopen it and confirm the same configuration reconnects.

## Code Signing Note

Unsigned builds are suitable for personal/experimental validation. Before a public Windows release, configure Authenticode signing (e.g., Azure Trusted Signing or an EV/OV certificate via `signtool.exe` in `tauri.windows.conf.json`) to avoid SmartScreen warnings.
