# Coplayer

Read `README.md` and the active subphase in `docs/implementation-plan.md` before changing code. Product rules live in `docs/product-decisions.md`, acceptance scenarios in `docs/acceptance-criteria.md`, and terminology in `CONTEXT.md`.

- Write code, identifiers, commit messages, and pull request titles and descriptions in English. Use English for all new or revised implementation documentation, including plans, technical design notes, and verification records.
- Keep the initial UI in Brazilian Portuguese. Bilingual product acceptance remains a separate subphase.
- In Rust and TypeScript (including Vue scripts), use one blank line between distinct steps, between independent guard clauses, and before the final return or Rust tail expression in nontrivial functions. Keep closely related statements together. Never stack blank lines.
- In Rust, keep control flow flat and functions cohesive: avoid nested `if` blocks (prefer early-return guards, `let ... else`, `continue`/`break`, `?`, `if let` chains, or `match`) and extract long or multi-phase functions into private helper functions or methods (preferring free functions over `&mut self` methods when disjoint field borrows are needed, without cloning just to extract or obscuring lock lifetimes).
- Keep the UI in Vue/TypeScript and business rules in Rust. Platform integrations and provider adapters must remain separate from domain rules. Do not introduce a distributed Node/Python backend.
- Keep campaign provider dispatch as a closed Rust `enum` while only two providers exist. When adding a third campaign chat provider (e.g., Custom BYOK), extract a dedicated `ChatProvider` trait scoped strictly to structured campaign chat (separate from Technical Proof 0.2's `Plain` mode) so every provider satisfies the same behavioral contract (Liskov substitution) at the type level.
- Work within the requested subphase. Do not present a scaffold, simulated provider, browser preview, or successful build as evidence of subscription access, capture, overlay, or Gaming Mode support.
- Preserve unrelated changes and the approved specifications. Record decisions and evidence in the implementation plan; mark a subphase complete only after its acceptance checks pass.
- Use npm and commit both package lockfiles when dependencies change. The Rust toolchain is pinned in `rust-toolchain.toml`.
- Run `npm run build`, `npm run check:rust`, and the relevant tests. Run `npm run build:desktop` for desktop/bootstrap changes. Inspect the native app when changing its integration; browser rendering alone does not validate Tauri IPC.
- Comment `/ci` on a pull request to run the macOS, Linux, and Windows suites and JavaScript lint. Use `/ci-macos`, `/ci-linux`, or `/ci-windows` to run one platform suite. Repository owners, members, and collaborators can trigger these checks. Use **Actions → Run workflow** to run an individual command for a selected platform. Pushes and pull requests do not start CI automatically.
- Never commit credentials, runtime authentication directories, screenshots of real campaigns, or local user data. Use ignored local paths for temporary validation artifacts.

Avoid empty abstraction layers and mock product features that imply capabilities the project has yet to implement.
