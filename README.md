<img src="public/coplayer.png" alt="Coplayer owl mascot" width="96" height="96" />

# Coplayer

Coplayer is an advisory copilot for strategy games, starting with Victoria 3. It examines screenshots requested by the player, explains the situation, and compares options based on the player's priorities. Integration with a private knowledge base / RAG service (`coplayer-content-host`) is optional and disabled by default; Coplayer works standalone using only the player's questions, screenshots, and local campaign memory.

## Project status

- **0.1 completed on 2026-11-07.** The desktop foundation uses Tauri 2, Rust, Vue 3, and TypeScript. The macOS build and Vue–Rust communication were verified in the native app.
- **0.2 completed.** Real analysis through the subscription, cancellation, and failure recovery were verified in the app with the bundled runtime.
- **0.3 accepted by the player for Victoria 3 in windowed mode.** The checks covered clean capture, the overlay panel, hardware keyboard shortcuts, focus restoration, and removing or repositioning the floating icon. The implementation plan tracks the remaining scenarios.
- **0.4 resumed on Legion Go S with SteamOS.** GitHub Actions built and verified the experimental Linux package. A public prerelease is available and on-device validation is pending.
- **0.5 completed on macOS.** Checks covered the SQLite catalog, attachment recovery after restart, and a regression test using the real subscription.
- **1.1 completed.** Campaigns have a name, game version, confirmed DLCs, persistent chat sessions and drafts, and a historical record of their original configuration.
- **1.2 completed within the agreed synthetic test scope.** The native app checks covered capture by button and shortcut, focus, attachment removal, isolation between chats, and recovery of local messages with images after restart. Regression testing in Victoria 3 is pending.
- **1.3 in progress on macOS.** Campaign chats can send requests and receive replies through a ChatGPT subscription. The native app checks covered analysis of a saved synthetic capture, a follow-up question, cancellation before submission, and history recovery. Full acceptance is in progress.

The first personal release targets macOS. Early SteamOS evaluation targets the Legion Go S, with Steam Deck validation outside its scope. Gaming Mode remains scheduled for later.

## Path of Exile 2

Choose **Path of Exile 2** when creating a campaign and enter the complete patch shown by the client. The optional loopback knowledge service can use a locally imported RePoE release. The original 1.0.0 pilot contains a small set of English support interactions and Act 1 rewards. Ask in Portuguese or English and include the support tier, for example “Tiro Múltiplo I combina com Lightning Arrow?”. The resolver sends entity keys and configuration to the service. The chat provider receives the player request and approved evidence through the existing chat flow.

PoE2 requires an exact matching release. Include the lowercase hotfix letter when applicable. Use a five-part RePoE revision only if you have confirmed its correspondence with your game. The client never converts a data revision into a patch number. Missing coverage, ambiguous aliases and unknown terms leave chat available without indexed evidence.

The importer publishes a local vocabulary for each release. The next request picks up the updated labels without an app rebuild. Ask about a named passive, ascendancy or unique by its full English name or a supplied Portuguese alias. Include a distinguishing label when names repeat. Include the gem level when asking about progression, for example “Bola de Fogo no nível 12”. Existing custom campaigns keep their original identity. Use the manual shortcut for one screenshot at a time. The PoE2 preset does not grant live voice capture. Saved screenshots follow the existing sharing settings.

## Local MCP on macOS and Windows

Open Coplayer and select **Configurações do overlay → MCP local**. Choose **ChatGPT Desktop**, **Claude Desktop**, or **Outro cliente (stdio)** and copy its setup prompt. Coplayer fills in the catalog, extension, or stdio settings for the current installation. Claude Desktop uses a generated extension on macOS and a `claude_desktop_config.json` entry for the installed `coplayer.exe --mcp-stdio` bridge on Windows. You can edit and restore each prompt independently. **Copiar prompt anterior** is available if you customized the original shared prompt. If you installed the session-based pilot, replace its temporary catalog or extension with the one shown here.

By default, while Coplayer runs, local clients under your macOS or Windows account can read all campaigns, their recorded memory and saved captures, including new captures. When automatic updates are enabled, after reading a capture the agent is instructed to call `propose_capture_memory` on the same connection. Coplayer applies the chat validation rules, records supported observations, and sends uncertain or conflicting proposals to the existing in-app confirmation queue. Reading the image alone does not change memory. Clients can use the active campaign or choose one by ID. The receiving agent may process this information according to its own data handling settings. Quitting Coplayer closes connections. The same configuration works after restarting the app.

### Shared campaign memory

In **Configurações do overlay → MCP local**, turn on **Atualizar campanha automaticamente** to allow memory updates from conversations and saved captures. This switch applies immediately to all local clients. It starts off, including when upgrading from the earlier category settings. When off, clients can still read shared information. Sensitive changes and conflicts require confirmation. **Privacidade avançada** can limit sharing to the active campaign independently.

The external assistant can use `update_campaign_memory` for the active campaign even when no captures exist. Coplayer stores attributed statements and changes it receives through tools. The assistant decides when to call them. For an eligible pending change, the assistant can explain it and ask for an explicit spoken answer. Coplayer receives the client's reported decision through `resolve_campaign_confirmation`. Country and in-game date use the same review path. For version or active DLCs the assistant uses `propose_campaign_configuration`, reads back the full resulting configuration and waits for a separate explicit answer. Omitted fields stay unchanged. An empty list means no active DLCs. Only destructive actions, privacy and security settings require manual handling. The app does not receive or authenticate audio.

For an on-demand screenshot, select **Janela do jogo** in **Geral**, check the selected window and enable **Permitir captura por voz** in **MCP local**. Every connected local client can then call `capture_game_screen` for that window in the active campaign. A direct request or saying “pronto” after the assistant offers to capture a specific view should trigger one fresh image. The client reports intent and can also call the tool from text. Coplayer does not verify speech or monitor the screen continuously.

The grant starts off and ends on revocation, campaign or target change, switching to display mode or app exit. Revocation stops future screenshots. Saved screenshots remain in campaign storage, available through normal MCP sharing, outside the chat draft. Memory updates use the independent automatic update setting. Manual capture and spoken descriptions remain available.

Review pending items in campaign memory. Open **Alterações por conversa na campanha ativa** to refresh the last 50 changes and undo a current change. A saved custom setup prompt stays intact. Reconnect clients to refresh their tool list and server instructions.

Ask the assistant to resume play. `get_session_briefing` reads the active campaign without changing it. With automatic updates enabled, `start_game_session` opens or resumes one session per campaign, retaining the original chat reference across connections and restarts. Explicitly stopping play tells the client to reconcile missing changes using existing memory tools and call `end_game_session`. The latest closing report is available to both desktop agents and new internal chat requests. Reports are historical notes. Only acknowledged updates change campaign facts. Closing revokes the current capture grant. Disconnecting leaves the session open.

Ask the assistant to leave a plan in a named conversation. `list_conversations` identifies the selected chat and the session default. The assistant should clarify ambiguous names. `get_conversation_history` returns the newest page in chronological order, including internal replies and reported external authors. It excludes drafts and image bytes. With automatic updates enabled, `append_conversation_message` saves a note, summary, answer or question by chat ID in the active campaign. Reusing the same request ID and content returns the original receipt. Open the conversation history to review it. Sending a saved entry to an internal provider requires a separate action.

For new messages, Coplayer recognizes Codex, ChatGPT and Claude from the MCP initialization name. It preserves explicit player quotations and falls back to the reported author or “Outro assistente” for unknown clients. These are attribution labels supplied by clients and do not authenticate the sender.

To import a screenshot, enable automatic updates, attach a PNG or JPEG to the assistant and ask to save it in a named chat. If the client cannot forward the exact bytes, ask it to open the Coplayer file picker. Select one image up to 8 MiB and 4096 pixels per side. Import requires no live capture permission. It stores a local image in the chat and makes it available under the campaign’s sharing policy. The assistant should call `read_capture` for the returned ID before submitting observations. The original time can be unknown.

Ask for an earlier decision or a comparison of dated observations. `get_campaign_timeline` orders saved versions by recording time and keeps game dates separate. `get_comparison_context` checks the indicator key, unit and game dates, including date precision. Use year-first numeric dates and include any reporting interval in the unit. The assistant should explain missing evidence and avoid inferring causes from timing.

Ask the assistant to save an ordered plan, report progress or switch between concise advisor, teacher and strategist styles. `get_strategy_plan` retrieves the current or a numbered version. `update_strategy_plan` requires automatic updates and the current plan version. Progress requires a player report or a current observation reference. The briefing includes up to three unfinished actions. Ask to display a saved plan, priorities or comparison with `show_overlay_content`. Press Escape to dismiss the card. The side panels start collapsed and open with F1 and F2.

The [voice-first MCP plan](docs/voice-mcp.md) tracks desktop trials. Voice confirmation and screenshot suggestions still need separate verification in ChatGPT and Claude.

```mermaid
flowchart LR
    A["ChatGPT Voice"] <-->|MCP| D["Coplayer"]
    B["Claude Voice"] <-->|MCP| D
    C["In-app chat"] <--> D
    D <--> E[("Shared campaign memory")]
    E --- F["Objectives"]
    E --- G["Strategies"]
    E --- H["Decisions"]
    E --- I["Events"]
    E --- J["Game state"]
```

## Development

The Linux package passed CI and is available as an [experimental prerelease](https://github.com/luccazii/coplayer/releases/tag/v0.1.0-legion.1). The [Legion guide](docs/legion-proof.md) describes how to validate it on a Legion Go S with SteamOS. Linux capture, overlay, and focus integration remain pending, along with on-device validation.

```sh
nvm use
source "$HOME/.cargo/env"
npm ci
npm run prepare:runtime
npm run dev:desktop
```

See [Local development](docs/development.md) for prerequisites, checks, and component boundaries. Use `npm run dev` for a web preview and the desktop app to connect to the Rust core.

See [AGENTS.md](AGENTS.md) for repository instructions, including the English-language requirement for pull requests and implementation documentation.

### Desktop releases

In **Actions**, choose **Desktop release (all platforms)** or an individual release workflow, then select **Run workflow**. Choose the branch or tag to build and enter a release tag such as `v0.1.0-preview.1`. Releases default to prerelease. Enable **Create as draft release** to review the release before publishing.

| Workflow | Package |
| --- | --- |
| **Windows x86_64 release** | Per-user NSIS installer and [Windows verification guide](docs/windows-proof.md) |
| **Linux x86_64 release** | Experimental Legion archive with the AppImage, launcher, and [Legion verification guide](docs/legion-proof.md) |
| **macOS ARM64 release** | ZIP with the ad hoc signed, unnotarized app for macOS 14+ on Apple Silicon |

The combined workflow builds all three packages from the selected commit in parallel and creates one GitHub Release with the packages and checksums after every build passes. If the release tag already exists, it must point to that commit.

## Documentation

| Document | Purpose |
| --- | --- |
| [Implementation plan](docs/implementation-plan.md) | Subphase deliverables, dependencies, completion criteria, and verification records |
| [Interface references](docs/interface-reference.md) | Active compact overlay reference ([PR #23](docs/referencias/overlay-compacto/overlay-releitura.jpg) / [PR #5](docs/referencias/overlay-compacto/overlay.png)) and the preserved fullscreen exploration |
| [Local development](docs/development.md) | Environment, commands, and component boundaries |
| [Subscription proof](docs/runtime-proof.md) | Pinned runtime, isolated authentication, images, and terminal states |
| [ChatGPT plan usage study](docs/chatgpt-plan-usage-study.md) | Recommended migration for the standalone desktop app and proposed native validation |
| [Local core contracts](docs/core-contracts.md) | Persistent attachments, IPC, limits, recovery, and the runtime manifest |
| [macOS proof](docs/platform-proof.md) | Capture, overlay panel, focus, permissions, and validation steps |
| [Product and MVP](docs/product-decisions.md) | Canonical source for approved decisions and first-release workflows |
| [Acceptance criteria](docs/acceptance-criteria.md) | Verifiable scenarios for the first release |
| [Post-MVP roadmap](docs/roadmap.md) | Approved post-MVP rules and options still under consideration |
| [Technology stack](docs/stack.md) | Selected stack, responsibilities, evidence, and validation conditions |
| [Architecture decision](docs/adr/0001-desktop-stack.md) | Rationale for choosing Tauri with Rust and Vue |
| [Technical readiness](docs/technical-readiness.md) | Open assessments and implementation choices |
| [Glossary](CONTEXT.md) | Domain terminology |

The [subscription](docs/chatgpt-subscription-feasibility.md), [SDK](docs/codex-sdk-feasibility.md), and [integration examples](docs/subscription-integration-examples.md) research documents preserve the evidence and recommendations available at the time. Refer to the architecture decision and verification records for confirmed decisions and test results. For questions of scope, Product and MVP and the Post-MVP roadmap take precedence. Technology stack documents the current choices, and Technical readiness tracks open decisions.

Implementation began with 0.1 after the plan was approved. The player authorized parallel development of 0.2 and 0.3 with separate acceptance checks. The player later authorized the public repository and the experimental Linux prerelease for the Legion evaluation. Stable distribution remains outside the scope of this release.
