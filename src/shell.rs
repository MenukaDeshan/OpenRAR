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

use crate::icons::write_app_ico;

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
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("Default app open is only implemented on Windows".into())
    }
}

/// List available Windows drive roots (e.g. `C:\`, `D:\`).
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
    if drives.is_empty() {
        drives.push(PathBuf::from("."));
    }
    drives
}

/// Return default user directories (Desktop, Downloads, Documents, Home).
pub fn default_favorites() -> Vec<(String, PathBuf)> {
    let mut list = Vec::new();
    if let Ok(home) = std::env::var("USERPROFILE") {
        let base = PathBuf::from(home);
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

/// Check both classic HKCU and Windows 11 modern Sparse MSIX shell integration.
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
    #[cfg(not(target_os = "windows"))]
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

fn reg_delete(key: &str) {
    let _ = hidden_cmd("reg").args(["delete", key, "/f"]).output();
}

/// Install BOTH classic HKCU right-click menu AND Windows 11 modern top-level `OpenRAR >` Sparse MSIX menu.
pub fn install_context_menu_for_dir(install_dir: &Path) -> Result<ShellInstallReport, String> {
    let exe = install_dir.join("openrar.exe");
    let exe_str = exe.display().to_string();
    let ico_path = install_dir.join("openrar.ico");
    write_app_ico(&ico_path).map_err(|e| format!("Failed to write openrar.ico: {e}"))?;
    let ico_str = ico_path.display().to_string();

    // 1. Classic HKCU cascading menu (works on Windows 10 + Windows 11 "Show more options", zero admin)
    for scope in [
        r"HKCU\Software\Classes\*\shell\OpenRAR",
        r"HKCU\Software\Classes\Directory\shell\OpenRAR",
    ] {
        reg_add(scope, Some("MUIVerb"), "OpenRAR")?;
        reg_add(scope, Some("Icon"), &ico_str)?;
        reg_add(scope, Some("SubCommands"), "")?;

        let add_dialog = format!(r"{scope}\shell\01_add_archive");
        reg_add(&add_dialog, Some("MUIVerb"), "Add to archive...")?;
        reg_add(&add_dialog, Some("Icon"), &ico_str)?;
        reg_add(
            &format!(r"{add_dialog}\command"),
            None,
            &format!("\"{exe_str}\" --add \"%1\""),
        )?;

        let quick_zip = format!(r"{scope}\shell\02_quick_zip");
        reg_add(&quick_zip, Some("MUIVerb"), "Add to \".zip\"")?;
        reg_add(&quick_zip, Some("Icon"), &ico_str)?;
        reg_add(
            &format!(r"{quick_zip}\command"),
            None,
            &format!("\"{exe_str}\" --quick-zip \"%1\""),
        )?;

        let quick_7z = format!(r"{scope}\shell\03_quick_7z");
        reg_add(&quick_7z, Some("MUIVerb"), "Add to \".7z\"")?;
        reg_add(&quick_7z, Some("Icon"), &ico_str)?;
        reg_add(
            &format!(r"{quick_7z}\command"),
            None,
            &format!("\"{exe_str}\" --quick-7z \"%1\""),
        )?;

        let open_here = format!(r"{scope}\shell\04_open");
        reg_add(&open_here, Some("MUIVerb"), "Open with OpenRAR")?;
        reg_add(&open_here, Some("Icon"), &ico_str)?;
        reg_add(
            &format!(r"{open_here}\command"),
            None,
            &format!("\"{exe_str}\" \"%1\""),
        )?;
    }

    for ext in ARCHIVE_EXTS {
        let base = format!(r"HKCU\Software\Classes\SystemFileAssociations\{ext}\shell\OpenRAR_Extract");
        reg_add(&base, Some("MUIVerb"), "OpenRAR Extract")?;
        reg_add(&base, Some("Icon"), &ico_str)?;
        reg_add(&base, Some("SubCommands"), "")?;

        let ex_open = format!(r"{base}\shell\01_open");
        reg_add(&ex_open, Some("MUIVerb"), "Open with OpenRAR")?;
        reg_add(&ex_open, Some("Icon"), &ico_str)?;
        reg_add(
            &format!(r"{ex_open}\command"),
            None,
            &format!("\"{exe_str}\" \"%1\""),
        )?;

        let ex_to = format!(r"{base}\shell\02_extract_to");
        reg_add(&ex_to, Some("MUIVerb"), "Extract files...")?;
        reg_add(&ex_to, Some("Icon"), &ico_str)?;
        reg_add(
            &format!(r"{ex_to}\command"),
            None,
            &format!("\"{exe_str}\" --extract-dialog \"%1\""),
        )?;

        let ex_here = format!(r"{base}\shell\03_extract_here");
        reg_add(&ex_here, Some("MUIVerb"), "Extract Here")?;
        reg_add(&ex_here, Some("Icon"), &ico_str)?;
        reg_add(
            &format!(r"{ex_here}\command"),
            None,
            &format!("\"{exe_str}\" --extract-here \"%1\""),
        )?;

        let ex_folder = format!(r"{base}\shell\04_extract_folder");
        reg_add(&ex_folder, Some("MUIVerb"), "Extract to subfolder")?;
        reg_add(&ex_folder, Some("Icon"), &ico_str)?;
        reg_add(
            &format!(r"{ex_folder}\command"),
            None,
            &format!("\"{exe_str}\" --extract-folder \"%1\""),
        )?;
    }

    // 2. Windows 11 Modern Top-Level Context Menu (Sparse MSIX + IExplorerCommand DLL)
    let (win11_modern_ok, win11_note) = register_win11_sparse_package(install_dir);

    Ok(ShellInstallReport {
        classic_ok: true,
        win11_modern_ok,
        win11_note,
    })
}

pub fn install_context_menu() -> Result<ShellInstallReport, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot resolve openrar.exe: {e}"))?;
    let dir = exe.parent().unwrap_or_else(|| Path::new("."));
    install_context_menu_for_dir(dir)
}

/// Register the Windows 11 Sparse MSIX package (`AppxManifest.xml` or `OpenRARExtPackage.msix`).
fn register_win11_sparse_package(install_dir: &Path) -> (bool, Option<String>) {
    let dll = install_dir.join("openrar_ext.dll");
    let manifest = install_dir.join("shell_pkg").join("AppxManifest.xml");
    let msix = install_dir.join("OpenRARExtPackage.msix");

    if !dll.is_file() {
        return (
            false,
            Some("openrar_ext.dll not found next to openrar.exe (classic menu installed).".into()),
        );
    }

    let ps_cmd = if manifest.is_file() {
        format!(
            "Get-AppxPackage -Name 'OpenRAR.ShellExtension' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue; Add-AppxPackage -Register '{}' -ExternalLocation '{}'",
            manifest.display(),
            install_dir.display()
        )
    } else if msix.is_file() {
        format!(
            "Get-AppxPackage -Name 'OpenRAR.ShellExtension' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue; Add-AppxPackage -Path '{}' -ExternalLocation '{}'",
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

/// Remove BOTH classic HKCU and Windows 11 modern Sparse MSIX shell integration.
pub fn uninstall_context_menu() {
    reg_delete(r"HKCU\Software\Classes\*\shell\OpenRAR");
    reg_delete(r"HKCU\Software\Classes\Directory\shell\OpenRAR");
    for ext in ARCHIVE_EXTS {
        reg_delete(&format!(
            r"HKCU\Software\Classes\SystemFileAssociations\{ext}\shell\OpenRAR_Extract"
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

/// Associate archive file extensions with OpenRAR per-user (HKCU).
pub fn register_file_associations(install_dir: &Path) -> Result<(), String> {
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

pub fn unregister_file_associations() {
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
