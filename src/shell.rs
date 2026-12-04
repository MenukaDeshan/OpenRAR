use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
fn hidden_cmd(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(not(target_os = "windows"))]
fn hidden_cmd(program: &str) -> Command {
    Command::new(program)
}

#[cfg(target_os = "windows")]
use crate::icons::write_app_ico;
#[cfg(target_os = "linux")]
use crate::icons::write_app_png;

pub const ARCHIVE_EXTS: &[&str] = &[".rar", ".zip", ".7z", ".tar", ".tgz", ".gz"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellIntegrationStatus {
    pub classic_installed: bool,
    pub win11_modern_installed: bool,
}

#[derive(Debug, Clone)]
pub struct ShellInstallReport {
    pub classic_ok: bool,
    pub win11_modern_ok: bool,
    pub win11_note: Option<String>,
}

/// Open a file or folder with the operating system's default application.
pub fn open_with_default_app(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        hidden_cmd("cmd")
            .args(["/C", "start", "", &path.display().to_string()])
            .spawn()
            .map_err(|e| format!("Failed to open file: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        hidden_cmd("open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to open file: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        hidden_cmd("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to open file: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = path;
        Err("Opening with default app is not supported on this OS".into())
    }
}

/// List available filesystem roots / mounted volumes across Windows, macOS, and Linux.
pub fn list_drives() -> Vec<PathBuf> {
    let mut drives = Vec::new();
    #[cfg(target_os = "windows")]
    {
        for letter in b'A'..=b'Z' {
            let root = PathBuf::from(format!("{}:\\", letter as char));
            if root.exists() {
                drives.push(root);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        drives.push(PathBuf::from("/"));
        if let Ok(entries) = std::fs::read_dir("/Volumes") {
            let mut vols: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            vols.sort();
            drives.extend(vols);
        }
    }
    #[cfg(target_os = "linux")]
    {
        drives.push(PathBuf::from("/"));
        let user = std::env::var("USER").unwrap_or_default();
        let mount_bases = [
            PathBuf::from(format!("/media/{user}")),
            PathBuf::from(format!("/run/media/{user}")),
            PathBuf::from("/mnt"),
        ];
        for base in mount_bases {
            if let Ok(entries) = std::fs::read_dir(base) {
                let mut vols: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                vols.sort();
                drives.extend(vols);
            }
        }
    }
    if drives.is_empty() {
        drives.push(PathBuf::from("."));
    }
    drives
}

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var("USERPROFILE").ok().map(PathBuf::from)
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("HOME").ok().map(PathBuf::from)
    }
}

/// Return default user directories (Desktop, Downloads, Documents, Home).
pub fn default_favorites() -> Vec<(String, PathBuf)> {
    let mut list = Vec::new();
    if let Some(base) = user_home_dir() {
        for name in ["Desktop", "Downloads", "Documents"] {
            let p = base.join(name);
            if p.exists() {
                list.push((name.to_string(), p));
            }
        }
        list.push(("Home".to_string(), base));
    }
    list
}

/// Check OS shell / desktop integration status.
pub fn shell_integration_status() -> ShellIntegrationStatus {
    ShellIntegrationStatus {
        classic_installed: is_context_menu_installed(),
        win11_modern_installed: is_win11_modern_menu_installed(),
    }
}

pub fn is_context_menu_installed() -> bool {
    #[cfg(target_os = "windows")]
    {
        hidden_cmd("reg")
            .args(["query", r"HKCU\Software\Classes\*\shell\OpenRAR"])
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(target_os = "linux")]
    {
        linux_desktop_entry_path().is_some_and(|p| p.is_file())
    }
    #[cfg(target_os = "macos")]
    {
        Path::new("/Applications/OpenRAR.app").exists()
            || std::env::current_exe()
                .ok()
                .is_some_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        false
    }
}

pub fn is_win11_modern_menu_installed() -> bool {
    #[cfg(target_os = "windows")]
    {
        let out = hidden_cmd("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "if (Get-AppxPackage -Name 'OpenRAR.ShellExtension' -ErrorAction SilentlyContinue) { exit 0 } else { exit 1 }",
            ])
            .output();
        out.is_ok_and(|o| o.status.success())
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
fn linux_desktop_entry_path() -> Option<PathBuf> {
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| user_home_dir().map(|h| h.join(".local/share")))?;
    Some(base.join("applications").join("openrar.desktop"))
}

#[cfg(target_os = "linux")]
fn linux_icon_path() -> Option<PathBuf> {
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| user_home_dir().map(|h| h.join(".local/share")))?;
    Some(base.join("icons/hicolor/256x256/apps/openrar.png"))
}

#[cfg(target_os = "windows")]
fn reg_add(key: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
    let mut cmd = hidden_cmd("reg");
    cmd.arg("add").arg(key);
    match value_name {
        Some(name) => {
            cmd.arg("/v").arg(name);
        }
        None => {
            cmd.arg("/ve");
        }
    }
    cmd.args(["/t", "REG_SZ", "/d", data, "/f"]);
    let out = cmd.output().map_err(|e| format!("reg.exe failed: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn reg_delete(key: &str) {
    let _ = hidden_cmd("reg").args(["delete", key, "/f"]).output();
}

/// Install OS shell / desktop integration for the given installation directory.
pub fn install_context_menu_for_dir(install_dir: &Path) -> Result<ShellInstallReport, String> {
    #[cfg(target_os = "windows")]
    {
        let exe = install_dir.join("openrar.exe");
        let exe_str = exe.display().to_string();
        let ico_path = install_dir.join("openrar.ico");
        let _ = write_app_ico(&ico_path);
        let icon_val = if ico_path.is_file() {
            ico_path.display().to_string()
        } else {
            format!("{exe_str},0")
        };

        // Clean up any legacy/duplicate keys first so only one OpenRAR menu appears
        reg_delete(r"HKCU\Software\Classes\*\shell\OpenRAR");
        reg_delete(r"HKCU\Software\Classes\Directory\shell\OpenRAR");
        for ext in ARCHIVE_EXTS {
            reg_delete(&format!(
                r"HKCU\Software\Classes\SystemFileAssociations\{ext}\shell\OpenRAR_Extract"
            ));
            reg_delete(&format!(
                r"HKCU\Software\Classes\SystemFileAssociations\{ext}\shell\OpenRAR"
            ));
        }

        let non_archive_filter = r#"NOT System.FileExtension:=".rar" AND NOT System.FileExtension:=".zip" AND NOT System.FileExtension:=".7z" AND NOT System.FileExtension:=".tar" AND NOT System.FileExtension:=".tgz" AND NOT System.FileExtension:=".gz""#;

        // 1. Non-archive files: single OpenRAR dropdown
        let file_root = r"HKCU\Software\Classes\*\shell\OpenRAR";
        reg_add(file_root, Some("MUIVerb"), "OpenRAR")?;
        reg_add(file_root, Some("Icon"), &icon_val)?;
        reg_add(file_root, Some("SubCommands"), "")?;
        reg_add(file_root, Some("AppliesTo"), non_archive_filter)?;
        for (sub, label, cmd) in [
            ("01_add_archive", "Add to archive...", format!("\"{exe_str}\" --add \"%1\"")),
            ("02_quick_zip", "Add to ZIP here", format!("\"{exe_str}\" --quick-zip \"%1\"")),
            ("03_quick_7z", "Add to 7Z here", format!("\"{exe_str}\" --quick-7z \"%1\"")),
        ] {
            let k = format!(r"{file_root}\shell\{sub}");
            reg_add(&k, Some("MUIVerb"), label)?;
            reg_add(&k, Some("Icon"), &icon_val)?;
            reg_add(&format!(r"{k}\command"), None, &cmd)?;
        }

        // 2. Folders: single OpenRAR dropdown
        let dir_root = r"HKCU\Software\Classes\Directory\shell\OpenRAR";
        reg_add(dir_root, Some("MUIVerb"), "OpenRAR")?;
        reg_add(dir_root, Some("Icon"), &icon_val)?;
        reg_add(dir_root, Some("SubCommands"), "")?;
        for (sub, label, cmd) in [
            ("01_add_archive", "Add to archive...", format!("\"{exe_str}\" --add \"%1\"")),
            ("02_quick_zip", "Add to ZIP here", format!("\"{exe_str}\" --quick-zip \"%1\"")),
            ("03_quick_7z", "Add to 7Z here", format!("\"{exe_str}\" --quick-7z \"%1\"")),
            ("04_open", "Open folder in OpenRAR", format!("\"{exe_str}\" \"%1\"")),
        ] {
            let k = format!(r"{dir_root}\shell\{sub}");
            reg_add(&k, Some("MUIVerb"), label)?;
            reg_add(&k, Some("Icon"), &icon_val)?;
            reg_add(&format!(r"{k}\command"), None, &cmd)?;
        }

        // 3. Archive files: ONE combined OpenRAR dropdown (Extract + Open + Test + Add)
        for ext in ARCHIVE_EXTS {
            let root = format!(r"HKCU\Software\Classes\SystemFileAssociations\{ext}\shell\OpenRAR");
            reg_add(&root, Some("MUIVerb"), "OpenRAR")?;
            reg_add(&root, Some("Icon"), &icon_val)?;
            reg_add(&root, Some("SubCommands"), "")?;

            for (sub, label, cmd) in [
                ("01_open", "Open with OpenRAR", format!("\"{exe_str}\" \"%1\"")),
                ("02_extract_here", "Extract Here", format!("\"{exe_str}\" --extract-here \"%1\"")),
                ("03_extract_folder", "Extract to subfolder", format!("\"{exe_str}\" --extract-folder \"%1\"")),
                ("04_extract_to", "Extract files...", format!("\"{exe_str}\" --extract-dialog \"%1\"")),
                ("05_test", "Test archive", format!("\"{exe_str}\" --test \"%1\"")),
                ("06_add_archive", "Add to archive...", format!("\"{exe_str}\" --add \"%1\"")),
                ("07_quick_zip", "Add to ZIP here", format!("\"{exe_str}\" --quick-zip \"%1\"")),
                ("08_quick_7z", "Add to 7Z here", format!("\"{exe_str}\" --quick-7z \"%1\"")),
            ] {
                let k = format!(r"{root}\shell\{sub}");
                reg_add(&k, Some("MUIVerb"), label)?;
                reg_add(&k, Some("Icon"), &icon_val)?;
                reg_add(&format!(r"{k}\command"), None, &cmd)?;
            }
        }
        let _ = hidden_cmd("ie4uinit.exe").arg("-show").output();

        let (win11_ok, win11_note) = register_win11_sparse_package(install_dir);

        Ok(ShellInstallReport {
            classic_ok: true,
            win11_modern_ok: win11_ok,
            win11_note,
        })
    }

    #[cfg(target_os = "linux")]
    {
        let exe = install_dir.join("openrar");
        let desktop_path = linux_desktop_entry_path()
            .ok_or_else(|| "Cannot locate ~/.local/share/applications".to_string())?;
        if let Some(parent) = desktop_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let icon_name = if let Some(ico_dst) = linux_icon_path() {
            let _ = write_app_png(&ico_dst);
            ico_dst.display().to_string()
        } else {
            "openrar".to_string()
        };
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=OpenRAR\nComment=Fast open-source archive & file manager\nExec=\"{}\" %F\nIcon={}\nTerminal=false\nCategories=Utility;Archiving;Compression;\nMimeType=application/vnd.rar;application/x-rar-compressed;application/zip;application/x-7z-compressed;application/x-tar;application/gzip;application/x-compressed-tar;\n",
            exe.display(),
            icon_name
        );
        std::fs::write(&desktop_path, entry).map_err(|e| format!("Failed to write desktop file: {e}"))?;
        let _ = hidden_cmd("update-desktop-database")
            .arg(desktop_path.parent().unwrap_or_else(|| Path::new(".")))
            .output();
        Ok(ShellInstallReport {
            classic_ok: true,
            win11_modern_ok: false,
            win11_note: Some(format!("Registered Linux desktop entry at {}", desktop_path.display())),
        })
    }

    #[cfg(target_os = "macos")]
    {
        let _ = install_dir;
        Ok(ShellInstallReport {
            classic_ok: is_context_menu_installed(),
            win11_modern_ok: false,
            win11_note: Some("macOS Finder Open With associations are registered automatically when OpenRAR.app is in /Applications.".into()),
        })
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = install_dir;
        Err("Shell integration is not supported on this OS".into())
    }
}

pub fn install_context_menu() -> Result<ShellInstallReport, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot locate executable: {e}"))?;
    let dir = exe
        .parent()
        .ok_or_else(|| "Cannot determine installation folder".to_string())?;
    install_context_menu_for_dir(dir)
}

#[cfg(target_os = "windows")]
fn register_win11_sparse_package(install_dir: &Path) -> (bool, Option<String>) {
    let dll = install_dir.join("openrar_ext.dll");
    let manifest = install_dir.join("shell_pkg").join("AppxManifest.xml");
    let msix = install_dir.join("OpenRARExtPackage.msix");

    if !dll.is_file() {
        return (
            false,
            Some("openrar_ext.dll not found beside openrar.exe (classic menu installed).".into()),
        );
    }

    let ps_cmd = if manifest.is_file() {
        format!(
            "$ErrorActionPreference='Stop'; Get-AppxPackage -Name 'OpenRAR.ShellExtension' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue; Add-AppxPackage -Register '{}' -ExternalLocation '{}'",
            manifest.display(),
            install_dir.display()
        )
    } else if msix.is_file() {
        format!(
            "$ErrorActionPreference='Stop'; Get-AppxPackage -Name 'OpenRAR.ShellExtension' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue; Add-AppxPackage -Path '{}' -ExternalLocation '{}'",
            msix.display(),
            install_dir.display()
        )
    } else {
        return (
            false,
            Some("Sparse MSIX manifest not found (classic menu installed).".into()),
        );
    };

    match hidden_cmd("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
        .output()
    {
        Ok(out) if out.status.success() => (true, None),
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let hint = if stderr.contains("0x80073CFF") || stderr.contains("Developer") {
                "Enable Windows Settings -> System -> For developers -> Developer Mode (or trust the OpenRAR signing certificate) for the top-level Windows 11 menu; classic right-click menu is active now.".to_string()
            } else if stderr.is_empty() {
                "Windows 11 Sparse MSIX registration was declined; classic right-click menu is active.".to_string()
            } else {
                format!("Win11 top-level menu skipped ({stderr}); classic right-click menu is active.")
            };
            (false, Some(hint))
        }
        Err(e) => (false, Some(format!("PowerShell unavailable: {e}"))),
    }
}

/// Remove shell / desktop integration.
pub fn uninstall_context_menu() {
    #[cfg(target_os = "windows")]
    {
        reg_delete(r"HKCU\Software\Classes\*\shell\OpenRAR");
        reg_delete(r"HKCU\Software\Classes\Directory\shell\OpenRAR");
        for ext in ARCHIVE_EXTS {
            reg_delete(&format!(
                r"HKCU\Software\Classes\SystemFileAssociations\{ext}\shell\OpenRAR_Extract"
            ));
            reg_delete(&format!(
                r"HKCU\Software\Classes\SystemFileAssociations\{ext}\shell\OpenRAR"
            ));
        }
        let _ = hidden_cmd("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "Get-AppxPackage -Name 'OpenRAR.ShellExtension' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue",
            ])
            .output();
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(p) = linux_desktop_entry_path() {
            let _ = std::fs::remove_file(&p);
            if let Some(dir) = p.parent() {
                let _ = hidden_cmd("update-desktop-database").arg(dir).output();
            }
        }
        if let Some(ico) = linux_icon_path() {
            let _ = std::fs::remove_file(ico);
        }
    }
}

/// Associate archive file extensions with OpenRAR per-user (Windows HKCU).
pub fn register_file_associations(install_dir: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let exe = install_dir.join("openrar.exe");
        let ico = install_dir.join("openrar.ico");
        let icon_val = if ico.is_file() {
            format!("{},0", ico.display())
        } else {
            format!("{},0", exe.display())
        };

        reg_add(r"HKCU\Software\Classes\OpenRAR.Archive", None, "OpenRAR Archive")?;
        reg_add(r"HKCU\Software\Classes\OpenRAR.Archive\DefaultIcon", None, &icon_val)?;
        reg_add(
            r"HKCU\Software\Classes\OpenRAR.Archive\shell\open\command",
            None,
            &format!("\"{}\" \"%1\"", exe.display()),
        )?;

        for ext in ARCHIVE_EXTS {
            reg_add(&format!(r"HKCU\Software\Classes\{ext}"), None, "OpenRAR.Archive")?;
            reg_add(
                &format!(r"HKCU\Software\Classes\{ext}\OpenWithProgids"),
                Some("OpenRAR.Archive"),
                "",
            )?;
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = install_dir;
        Ok(())
    }
}

pub fn unregister_file_associations() {
    #[cfg(target_os = "windows")]
    {
        reg_delete(r"HKCU\Software\Classes\OpenRAR.Archive");
        for ext in ARCHIVE_EXTS {
            let _ = hidden_cmd("reg")
                .args([
                    "delete",
                    &format!(r"HKCU\Software\Classes\{ext}\OpenWithProgids"),
                    "/v",
                    "OpenRAR.Archive",
                    "/f",
                ])
                .output();
        }
    }
}