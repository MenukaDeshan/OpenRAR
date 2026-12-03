# Changelog

All notable changes to OpenRAR are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.0] - 2026-12-03

### Added
- Full cross-platform support for **Windows**, **macOS (Apple Silicon + Intel Universal)**, and **Linux (x64)**.
- Native OS shell integration in `src/shell.rs`: Windows Explorer (Win11 Sparse MSIX + HKCU), macOS Finder (`OpenRAR.app` bundle + `open` + `/Volumes`), and Linux desktop integration (`openrar.desktop` + `xdg-open` + `/media`/`/mnt`).
- Cross-platform auto-updater in `src/updater.rs` using WinHTTP on Windows and `curl` on macOS/Linux, with OS-specific asset detection (`.exe`, `.dmg`, `.deb`/`.tar.gz`) and XDG/macOS `Application Support` config paths.
- Multi-platform GitHub Actions release pipeline (`.github/workflows/release.yml`) building Windows `.exe`, macOS Universal `.dmg` + `.tar.gz`, and Linux `.deb` + `.tar.gz` with unified `SHA256SUMS.txt`.
- Windows 11 / macOS / Linux showcase website under `docs/`.

### Fixed
- Replaced all missing Unicode UI glyphs with custom vector icons painted directly on `egui::Painter` (`src/icons.rs`), eliminating tofu boxes (`▯`) across all operating systems.
- Preserved the default `MenukaDeshan/OpenRAR` update repository when `settings.ini` has a blank `repo=` field.
- Fixed fresh-checkout `cargo test --workspace` compilation when `crates/openrar-setup/payload.zip` has not yet been generated.
## [0.3.0] - 2026-12-03

### Added
- Native Windows 11 top-level right-click menu via `openrar_ext.dll` (`IExplorerCommand` + `IEnumExplorerCommand` COM shell extension) and Sparse MSIX package (`packaging/AppxManifest.xml`).
- Standalone one-screen Windows 11 Fluent GUI installer (`crates/openrar-setup`, `dist/OpenRAR-x64-0.3.0-Setup.exe`) with per-user install, Shortcuts, `PATH`, archive associations, and Windows *Installed Apps* uninstaller (`Uninstall.exe`).
- In-app WinHTTP auto-updater (`src/updater.rs`) with SHA-256 verification and `--update` in-place upgrade flow.
- GitHub Actions release workflow (`.github/workflows/release.yml`) and release automation helper (`scripts/push-update.ps1`).
- Open-source documentation suite (`README.md`, `LICENSE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `CHANGELOG.md`, and GitHub issue/PR templates).

### Fixed
- Eliminated rapid terminal window flashing during Windows 11 context-menu, file association, and shortcut registration by applying `CREATE_NO_WINDOW` (`0x0800_0000`) to all background `reg`, `powershell`, and `cmd` invocations in `openrar-setup` and `src/shell.rs`.

## [0.2.0] - 2026-12-02

### Added
- Windows 11 Fluent Light/Dark desktop GUI (`openrar.exe`) with unified Local File Manager and Archive Explorer.
- Custom multi-color OpenRAR logo (SVG, PNG, multi-size ICO) embedded into the executable and UI.
- Multi-color vector icons and full WinRAR-style toolbar (Add, Extract, Test, Find, Wizard, View, Info, Delete, Repair).
- Per-user `HKCU` Windows context menu registration scripts and in-app toggle.
- Zip-Slip path traversal protection, encrypted archive password prompts, ZIP delete/repair, and SHA-256 info inspection.

## [0.1.0] - 2026-12-01

### Added
- Initial Rust archive core (`src/archive.rs`) supporting RAR4/RAR5, ZIP, 7Z, TAR, TAR.GZ/TGZ, and GZ.
- Standalone `openrar-cli` command-line utility (`list`, `extract`, `test`, `create`).