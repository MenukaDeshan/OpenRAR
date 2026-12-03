<p align="center">
  <img src="assets/openrar-logo.png" alt="OpenRAR Logo" width="128" height="128" />
</p>

<h1 align="center">OpenRAR</h1>

<p align="center">
  <strong>A minimal, fast, open-source Fluent-style WinRAR alternative built in Rust for Windows, macOS, and Linux.</strong><br />
  Zero nag screens. Native Windows 11 context menu. Standalone per-user installer.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-v0.4.0-0078D4?style=flat-square" alt="Version v0.4.0" />
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-0FA97B?style=flat-square" alt="Windows, macOS, Linux" />
  <img src="https://img.shields.io/badge/language-Rust%202024-F26238?style=flat-square" alt="Rust 2024" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue?style=flat-square" alt="MIT License" /></a>
</p>

---

## Highlights

- **Windows 11 Fluent GUI (`openrar.exe`)**
  - Clean Fluent Light default with instant Dark mode toggle (`Options -> Switch Theme`)
  - Custom multi-color OpenRAR branding and crisp vector toolbar/file-type icons
  - Familiar WinRAR-style toolbar: **Add**, **Extract**, **Test**, **Find**, **Wizard**, **View**, **Info**, **Delete**, and **Repair**
  - Unified **Local File Manager + Archive Explorer** (breadcrumbs, Back/Forward/Up navigation, Drives & Favorites sidebar, List/Grid views, double-click archives to browse inside)
  - Floating progress dialog with elapsed time, ETA, **Minimize**, **Pause / Resume**, and **Cancel**
- **Native Windows 11 Top-Level Right-Click Menu (`openrar_ext.dll` + Sparse MSIX)**
  - Implements Windows 11 `IExplorerCommand` + `IEnumExplorerCommand` COM shell extension so **OpenRAR >** appears directly at the top level above *"Show more options"*
  - Context-aware actions: `Add to "<name>.zip"`, `Add to "<name>.7z"`, `Add to archive...`, `Extract Here`, `Extract to "<name>\"`, and `Test archive`
  - Also registers a per-user `HKCU\Software\Classes` classic context-menu fallback with zero Administrator privileges required
- **Standalone Per-User Installer (`OpenRAR-x64-0.4.0-Setup.exe`)**
  - Single-screen Fluent setup binary bundling `openrar.exe`, `openrar-cli.exe`, `openrar_ext.dll`, `openrar.ico`, and Windows 11 Sparse MSIX package assets
  - Installs cleanly to `%LOCALAPPDATA%\Programs\OpenRAR` with Start Menu & Desktop shortcuts, optional archive file associations, user `PATH` integration, silent background registration (`CREATE_NO_WINDOW`), and full *Settings -> Installed Apps* uninstaller (`Uninstall.exe`)
- **In-App Auto-Updater & CI Release Pipeline**
  - Startup update check plus `Help -> Check for Updates...` and `Options -> Auto-Update Settings...`
  - Downloads the release installer over WinHTTP, verifies its `SHA-256` checksum, runs `--update` in place, and relaunches OpenRAR
  - Automated GitHub Actions release workflow (`.github/workflows/release.yml`) and one-command version bump/tag script (`scripts/push-update.ps1`)
- **Security-First Extraction**
  - Built-in Zip-Slip path traversal protection on archive extraction
  - Encrypted archive password prompts (RAR, ZIP AES/ZipCrypto, 7Z AES-256)
  - Built-in SHA-256 archive inspection in the **Info** dialog

---

## Format Support

| Format | Browse / View | Extract | Test | Create | Delete / Repair |
| --- | :---: | :---: | :---: | :---: | :---: |
| **RAR** (RAR4 / RAR5) | Yes | Yes | Yes | - | - |
| **ZIP** | Yes | Yes | Yes | Yes (Store / Fast / Normal / Best) | Yes |
| **7Z** | Yes | Yes | Yes | Yes | - |
| **TAR** | Yes | Yes | Yes | Yes | - |
| **TAR.GZ / TGZ** | Yes | Yes | Yes | Yes | - |
| **GZ** | Yes | Yes | Yes | - | - |

---

## Installation

### Windows (x64 Standalone Installer)

1. Download `OpenRAR-x64-0.4.0-Setup.exe` from the [Releases](../../releases) page.
2. Optionally verify the checksum against `SHA256SUMS.txt`:
   ```powershell
   Get-FileHash .\OpenRAR-x64-0.4.0-Setup.exe -Algorithm SHA256
   ```
3. Run `OpenRAR-x64-0.4.0-Setup.exe` and click **Install**. No Administrator rights are required.

> **Windows 11 Top-Level Right-Click Menu Note:** Registering an unsigned Sparse MSIX shell extension requires Windows **Developer Mode** (*Settings -> System -> For developers*) or signing `OpenRARExtPackage.msix` with a trusted code-signing certificate. Even without Developer Mode, the classic right-click menu under *"Show more options"* works automatically.

### macOS (Apple Silicon & Intel Universal)

1. Download `OpenRAR-macOS-universal-0.4.0.dmg` from [Releases](../../releases).
2. Open the `.dmg` and drag **OpenRAR.app** into **Applications**.
3. If macOS Gatekeeper warns on an unsigned open-source build, run:
   ```bash
   xattr -cr /Applications/OpenRAR.app
   ```

### Linux (x64 `.deb` & portable `.tar.gz`)

- **Debian / Ubuntu:**
  ```bash
  sudo apt install ./OpenRAR-linux-x64-0.4.0.deb
  ```
- **Fedora / Arch / Any distro:**
  ```bash
  tar -xzf OpenRAR-linux-x64-0.4.0.tar.gz
  cd OpenRAR-0.4.0-linux-x64 && ./install.sh
  ```

### Option 2: Build from Source

#### Prerequisites
- Windows 10/11 (x64)
- [Rust toolchain](https://rustup.rs/) (stable, supporting Rust edition 2024)
- MSVC C++ Build Tools (Visual Studio Build Tools with *Desktop development with C++*)
- Optional: Windows 10/11 SDK (`makeappx.exe`) to pack `OpenRARExtPackage.msix`

#### Build & Test
```powershell
# Run all workspace unit tests
cargo test --workspace

# Run the desktop GUI in release mode
cargo run --release --bin openrar

# Build all binaries, Win11 Sparse MSIX package, and standalone Setup.exe
.\scripts\build-installer.ps1 -Version 0.4.0
```

The standalone installer and checksum file are generated in `dist/`:
- `dist\OpenRAR-x64-0.4.0-Setup.exe`
- `dist\SHA256SUMS.txt`

---

## CLI Usage (`openrar-cli`)

When installed via the setup executable, `openrar-cli` is added to your user `PATH`:

```powershell
# List archive contents
openrar-cli list archive.rar [-p <password>]

# Extract an archive
openrar-cli extract archive.zip [destination] [-p <password>] [--no-overwrite]

# Test archive integrity
openrar-cli test archive.7z [-p <password>]

# Create a new archive (zip, 7z, tar.gz, or tar)
openrar-cli create backup.zip .\src .\README.md --level best
```

---

## Architecture & Project Layout

```text
OpenRAR/
├── Cargo.toml                         # Workspace manifest & main openrar / openrar-cli crate
├── build.rs                           # Embeds Windows icon resource into openrar.exe
├── assets/                            # App logo (SVG, 1024px PNG, multi-size ICO)
├── src/
│   ├── main.rs                        # GUI entry point & CLI argument routing
│   ├── bin/cli.rs                     # Standalone openrar-cli executable
│   ├── archive.rs                     # RAR/ZIP/7Z/TAR/GZ engine, Zip-Slip guard, repair & SHA-256
│   ├── ui.rs                          # Windows 11 Fluent Light/Dark GUI
│   ├── icons.rs                       # Multi-color vector icons
│   ├── shell.rs                       # Context menu & file association registration
│   ├── updater.rs                     # WinHTTP auto-updater with SHA-256 verification
│   └── format.rs                      # Human-readable size and ratio helpers
├── crates/
│   ├── openrar-ext/                   # Windows 11 IExplorerCommand COM shell extension DLL
│   └── openrar-setup/                 # Self-extracting Fluent GUI installer & uninstaller
├── packaging/
│   └── AppxManifest.xml               # Sparse MSIX manifest for Win11 top-level Explorer menu
├── scripts/
│   ├── build-installer.ps1            # End-to-end release & installer build script
│   ├── push-update.ps1                # Version bump, test, tag, and GitHub push helper
│   ├── install-context-menu.ps1       # Standalone per-user context menu registration
│   └── uninstall-context-menu.ps1     # Standalone context menu cleanup
└── .github/workflows/release.yml      # Automated Windows build & GitHub Release workflow
```

---

## Releasing Updates

To bump the version across all workspace crates and `AppxManifest.xml`, run tests, tag, and trigger the GitHub Actions release pipeline:

```powershell
.\scripts\push-update.ps1 -Version 0.3.1
```

> **Auto-Updates:** OpenRAR checks `MenukaDeshan/OpenRAR` releases automatically on startup (`Options -> Auto-Update Settings...`) and verifies every downloaded installer against `SHA256SUMS.txt`.

---

## Contributing

Contributions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) and our [Code of Conduct](CODE_OF_CONDUCT.md) before opening a pull request.

## Security

To report a security issue (such as archive parser bugs or path traversal vulnerabilities), please see [SECURITY.md](SECURITY.md).

## License

OpenRAR is open-source software licensed under the [MIT License](LICENSE).