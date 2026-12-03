# Contributing to OpenRAR

Thank you for your interest in contributing to OpenRAR!

## Development Setup

1. **Install prerequisites (Windows x64):**
   - [Rust stable](https://rustup.rs/) (edition 2024 support)
   - Visual Studio Build Tools with *Desktop development with C++*
   - Optional: Windows 10/11 SDK (`makeappx.exe`) for building `OpenRARExtPackage.msix`
2. **Clone and verify your environment:**
   ```powershell
   git clone https://github.com/MenukaDeshan/OpenRAR.git
   cd OpenRAR
   cargo test --workspace
   ```
3. **Build the standalone installer locally:**
   ```powershell
   .\scripts\build-installer.ps1 -Version 0.3.0
   ```

## Workflow & Pull Requests

1. Fork the repository or create a feature/fix branch from `main`:
   - `feature/<short-name>` for new capabilities
   - `fix/<short-name>` for bug fixes
   - `docs/<short-name>` for documentation updates
2. Keep changes focused and modular.
3. Run `cargo test --workspace` and confirm zero warnings or regressions before opening a PR.
4. For changes affecting `openrar-setup` or `src/shell.rs`, verify that background child processes use `CREATE_NO_WINDOW` so no console windows flash during GUI execution.
5. Never commit build outputs (`/target`, `/dist`, `payload.zip`, `*.msix`) or secrets.

## Code Style

- Follow standard `rustfmt` formatting (`cargo fmt --all`).
- Keep UI changes aligned with Windows 11 Fluent Light and Dark themes.
- Add unit tests in `src/archive.rs` (or the relevant crate) for new archive formats, security guards, or bug fixes.

## Reporting Bugs & Requesting Features

Please use the GitHub Issue templates in `.github/ISSUE_TEMPLATE/` and include your Windows version, OpenRAR version, and reproduction steps.