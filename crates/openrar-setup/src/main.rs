#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::{self, File};
use std::io::{self, Cursor};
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
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense,
    Stroke, Vec2,
};
use image::imageops::FilterType;
use zip::ZipArchive;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const LOGO_PNG: &[u8] = include_bytes!("../../../assets/openrar-logo.png");
const PAYLOAD_ZIP: &[u8] = include_bytes!(env!("OPENRAR_PAYLOAD_ZIP"));
const ARCHIVE_EXTS: &[&str] = &[".rar", ".zip", ".7z", ".tar", ".tgz", ".gz"];

#[derive(Debug, Clone)]
enum SetupMode {
    Install,
    Update(PathBuf),
    Uninstall(PathBuf),
}

#[derive(Debug, Clone)]
struct InstallOptions {
    install_dir: String,
    context_menu: bool,
    file_assoc: bool,
    start_menu: bool,
    desktop_shortcut: bool,
    add_to_path: bool,
    auto_updates: bool,
}

#[derive(Debug)]
enum SetupEvent {
    Progress { pct: f32, step: String },
    Done { notes: Vec<String>, relaunch: bool },
    Error(String),
}

enum Screen {
    Configure,
    Running { pct: f32, step: String },
    Finished { notes: Vec<String> },
    Failed(String),
}

struct SetupApp {
    mode: SetupMode,
    opts: InstallOptions,
    screen: Screen,
    rx: Option<Receiver<SetupEvent>>,
    logo: Option<egui::TextureHandle>,
}

impl SetupApp {
    fn new(cc: &eframe::CreationContext<'_>, mode: SetupMode) -> Self {
        apply_fluent_light(&cc.egui_ctx);
        let default_dir = match &mode {
            SetupMode::Update(d) | SetupMode::Uninstall(d) => d.clone(),
            SetupMode::Install => {
                let local = std::env::var("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(|_| PathBuf::from("C:\\Program Files"));
                local.join("Programs").join("OpenRAR")
            }
        };

        let logo = image::load_from_memory(LOGO_PNG).ok().map(|img| {
            let r = img.resize_exact(128, 128, FilterType::Lanczos3).to_rgba8();
            let ci = ColorImage::from_rgba_unmultiplied([128, 128], r.as_raw());
            cc.egui_ctx
                .load_texture("setup_logo", ci, egui::TextureOptions::LINEAR)
        });

        let mut app = Self {
            mode: mode.clone(),
            opts: InstallOptions {
                install_dir: default_dir.display().to_string(),
                context_menu: true,
                file_assoc: true,
                start_menu: true,
                desktop_shortcut: false,
                add_to_path: true,
                auto_updates: true,
            },
            screen: Screen::Configure,
            rx: None,
            logo,
        };

        if matches!(mode, SetupMode::Update(_)) {
            app.start_install(&cc.egui_ctx, true);
        }

        app
    }

    fn start_install(&mut self, ctx: &egui::Context, is_update: bool) {
        let (tx, rx) = mpsc::channel();
        let ctx_c = ctx.clone();
        let opts = self.opts.clone();
        self.rx = Some(rx);
        self.screen = Screen::Running {
            pct: 0.05,
            step: if is_update {
                "Waiting for running OpenRAR to close…".into()
            } else {
                "Preparing installation…".into()
            },
        };

        thread::spawn(move || {
            let emit = |pct: f32, step: &str| {
                let _ = tx.send(SetupEvent::Progress {
                    pct,
                    step: step.to_string(),
                });
                ctx_c.request_repaint();
            };

            match run_install(&opts, is_update, &emit) {
                Ok(notes) => {
                    let _ = tx.send(SetupEvent::Done {
                        notes,
                        relaunch: is_update,
                    });
                }
                Err(e) => {
                    let _ = tx.send(SetupEvent::Error(e));
                }
            }
            ctx_c.request_repaint();
        });
    }

    fn start_uninstall(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let ctx_c = ctx.clone();
        let dir = PathBuf::from(self.opts.install_dir.trim());
        self.rx = Some(rx);
        self.screen = Screen::Running {
            pct: 0.1,
            step: "Removing OpenRAR…".into(),
        };

        thread::spawn(move || {
            let emit = |pct: f32, step: &str| {
                let _ = tx.send(SetupEvent::Progress {
                    pct,
                    step: step.to_string(),
                });
                ctx_c.request_repaint();
            };
            match run_uninstall(&dir, &emit) {
                Ok(notes) => {
                    let _ = tx.send(SetupEvent::Done {
                        notes,
                        relaunch: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(SetupEvent::Error(e));
                }
            }
            ctx_c.request_repaint();
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let mut done = false;
        let mut relaunch_and_close = false;
        if let Some(rx) = &self.rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    SetupEvent::Progress { pct, step } => {
                        self.screen = Screen::Running { pct, step };
                    }
                    SetupEvent::Done { notes, relaunch } => {
                        done = true;
                        relaunch_and_close = relaunch;
                        self.screen = Screen::Finished { notes };
                    }
                    SetupEvent::Error(e) => {
                        done = true;
                        self.screen = Screen::Failed(e);
                    }
                }
            }
        }
        if done {
            self.rx = None;
        }
        if relaunch_and_close {
            let exe = PathBuf::from(self.opts.install_dir.trim()).join("openrar.exe");
            let _ = Command::new(exe).spawn();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for SetupApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);

        let canvas = Color32::from_rgb(243, 246, 250);
        let surface = Color32::WHITE;
        let border = Color32::from_rgb(226, 232, 240);
        let text = Color32::from_rgb(24, 34, 48);
        let muted = Color32::from_rgb(100, 116, 139);
        let accent = Color32::from_rgb(0, 120, 212);
        let danger = Color32::from_rgb(220, 38, 38);
        let success = Color32::from_rgb(16, 185, 129);

        egui::CentralPanel::default()
            .frame(Frame::new().fill(canvas).inner_margin(Margin::same(22)))
            .show(ui, |ui| {
                // Header
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.logo {
                        ui.image(egui::load::SizedTexture::new(tex.id(), Vec2::new(46.0, 46.0)));
                        ui.add_space(6.0);
                    }
                    ui.vertical(|ui| {
                        let heading = match self.mode {
                            SetupMode::Install => format!("OpenRAR {VERSION} Setup"),
                            SetupMode::Update(_) => format!("Updating OpenRAR to {VERSION}"),
                            SetupMode::Uninstall(_) => "Uninstall OpenRAR".into(),
                        };
                        ui.label(RichText::new(heading).size(18.0).strong().color(text));
                        ui.label(
                            RichText::new("Minimal Windows 11 Fluent archive manager built in Rust")
                                .size(12.0)
                                .color(muted),
                        );
                    });
                });

                ui.add_space(16.0);

                Frame::new()
                    .fill(surface)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        match &self.screen {
                            Screen::Configure => {
                                if matches!(self.mode, SetupMode::Uninstall(_)) {
                                    ui.label(
                                        RichText::new("Remove OpenRAR from this PC?")
                                            .size(14.0)
                                            .strong()
                                            .color(text),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "Install folder: {}",
                                            self.opts.install_dir
                                        ))
                                        .size(12.0)
                                        .color(muted),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(
                                            "This removes Start Menu & Desktop shortcuts, file associations, Windows 11 right-click menu entries, and OpenRAR program files.",
                                        )
                                        .size(12.0)
                                        .color(muted),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new("Destination folder")
                                            .size(12.0)
                                            .color(muted),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.opts.install_dir)
                                                .desired_width(350.0),
                                        );
                                        if ui.button("Browse…").clicked() {
                                            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                                                self.opts.install_dir = d.display().to_string();
                                            }
                                        }
                                    });
                                    ui.add_space(12.0);
                                    ui.label(
                                        RichText::new("Integration & Shortcuts")
                                            .size(12.0)
                                            .strong()
                                            .color(text),
                                    );
                                    ui.add_space(4.0);
                                    ui.checkbox(
                                        &mut self.opts.context_menu,
                                        "Integrate OpenRAR into Windows 11 right-click menu",
                                    );
                                    ui.checkbox(
                                        &mut self.opts.file_assoc,
                                        "Associate archive files (.rar, .zip, .7z, .tar, .tar.gz, .gz)",
                                    );
                                    ui.checkbox(
                                        &mut self.opts.start_menu,
                                        "Add OpenRAR to Start Menu",
                                    );
                                    ui.checkbox(
                                        &mut self.opts.desktop_shortcut,
                                        "Create Desktop shortcut",
                                    );
                                    ui.checkbox(
                                        &mut self.opts.add_to_path,
                                        "Add openrar-cli to user PATH",
                                    );
                                    ui.checkbox(
                                        &mut self.opts.auto_updates,
                                        "Enable automatic update checks",
                                    );
                                }
                            }
                            Screen::Running { pct, step } => {
                                ui.add_space(16.0);
                                ui.label(RichText::new(step).size(13.0).color(text));
                                ui.add_space(10.0);
                                let (bar_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 12.0),
                                    Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    bar_rect,
                                    CornerRadius::same(6),
                                    Color32::from_rgb(229, 236, 246),
                                );
                                let fw = (bar_rect.width() * pct.clamp(0.0, 1.0)).max(12.0);
                                ui.painter().rect_filled(
                                    Rect::from_min_size(bar_rect.min, Vec2::new(fw, 12.0)),
                                    CornerRadius::same(6),
                                    accent,
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(format!("{}%", (pct * 100.0).round() as u32))
                                        .size(12.0)
                                        .color(muted),
                                );
                                ui.add_space(16.0);
                            }
                            Screen::Finished { notes } => {
                                let title = if matches!(self.mode, SetupMode::Uninstall(_)) {
                                    "OpenRAR has been uninstalled."
                                } else {
                                    "OpenRAR is ready to use."
                                };
                                ui.label(RichText::new(title).size(14.5).strong().color(success));
                                ui.add_space(8.0);
                                for n in notes {
                                    ui.label(RichText::new(format!("• {n}")).size(12.0).color(text));
                                }
                            }
                            Screen::Failed(err) => {
                                ui.label(RichText::new("Setup failed").size(14.0).strong().color(danger));
                                ui.add_space(6.0);
                                ui.label(RichText::new(err).size(12.0).color(text));
                            }
                        }
                    });

                ui.add_space(16.0);

                // Bottom action row
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        match &self.screen {
                            Screen::Configure => {
                                if matches!(self.mode, SetupMode::Uninstall(_)) {
                                    let btn = egui::Button::new(
                                        RichText::new("Uninstall").color(Color32::WHITE).strong(),
                                    )
                                    .fill(danger)
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(110.0, 32.0));
                                    if ui.add(btn).clicked() {
                                        self.start_uninstall(&ctx);
                                    }
                                } else {
                                    let btn = egui::Button::new(
                                        RichText::new("Install").color(Color32::WHITE).strong(),
                                    )
                                    .fill(accent)
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(110.0, 32.0));
                                    if ui
                                        .add_enabled(!self.opts.install_dir.trim().is_empty(), btn)
                                        .clicked()
                                    {
                                        self.start_install(&ctx, false);
                                    }
                                }
                                if ui.button("Cancel").clicked() {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                            Screen::Running { .. } => {
                                ui.spinner();
                            }
                            Screen::Finished { .. } => {
                                if !matches!(self.mode, SetupMode::Uninstall(_)) {
                                    let launch = egui::Button::new(
                                        RichText::new("Launch OpenRAR")
                                            .color(Color32::WHITE)
                                            .strong(),
                                    )
                                    .fill(accent)
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(130.0, 32.0));
                                    if ui.add(launch).clicked() {
                                        let exe = PathBuf::from(self.opts.install_dir.trim())
                                            .join("openrar.exe");
                                        let _ = Command::new(exe).spawn();
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    }
                                }
                                if ui.button("Finish").clicked() {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                            Screen::Failed(_) => {
                                if ui.button("Close").clicked() {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                        }
                    });
                });
            });
    }
}

fn run_install(
    opts: &InstallOptions,
    is_update: bool,
    emit: &dyn Fn(f32, &str),
) -> Result<Vec<String>, String> {
    let dest = PathBuf::from(opts.install_dir.trim());
    fs::create_dir_all(&dest).map_err(|e| format!("Cannot create install folder: {e}"))?;

    if is_update {
        // Give running openrar.exe a brief window to exit before overwriting binaries
        thread::sleep(Duration::from_millis(900));
    }

    emit(0.15, "Extracting OpenRAR binaries and shell extension…");
    if PAYLOAD_ZIP.len() < 32 {
        return Err("Installer payload is empty — run scripts/build-installer.ps1 to bundle binaries.".into());
    }

    let cursor = Cursor::new(PAYLOAD_ZIP);
    let mut archive = ZipArchive::new(cursor).map_err(|e| format!("Invalid payload archive: {e}"))?;
    let total = archive.len().max(1);
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry
            .name()
            .map_err(|e| e.to_string())?
            .into_owned();
        let target = dest.join(name.replace('/', "\\"));
        if entry.is_dir() || name.ends_with('/') {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else {
            if let Some(p) = target.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            // Retry briefly in case Explorer or old openrar.exe is releasing a handle
            let mut last_err = None;
            for _ in 0..5 {
                match File::create(&target) {
                    Ok(mut out) => {
                        io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
                        last_err = None;
                        break;
                    }
                    Err(e) => {
                        last_err = Some(e);
                        thread::sleep(Duration::from_millis(350));
                    }
                }
            }
            if let Some(e) = last_err {
                return Err(format!("Cannot write {}: {e}", target.display()));
            }
        }
        let frac = 0.15 + (0.45 * ((i + 1) as f32 / total as f32));
        emit(frac, &format!("Installing {name}…"));
    }

    // Copy self as Uninstall.exe inside the install directory
    emit(0.65, "Creating uninstaller…");
    if let Ok(self_exe) = std::env::current_exe() {
        let uninst = dest.join("Uninstall.exe");
        if self_exe != uninst {
            let _ = fs::copy(&self_exe, &uninst);
        }
    }

    let mut notes = vec![format!("Installed to {}", dest.display())];

    if opts.context_menu {
        emit(0.74, "Registering Windows 11 right-click menu…");
        install_hkcu_context_menu(&dest)?;
        let (modern_ok, modern_msg) = register_win11_sparse(&dest);
        if modern_ok {
            notes.push("Windows 11 top-level right-click menu (OpenRAR >) installed.".into());
        } else {
            notes.push(format!(
                "Classic right-click menu installed ({modern_msg})."
            ));
        }
    }

    if opts.file_assoc {
        emit(0.82, "Associating archive formats…");
        register_file_assoc(&dest)?;
        notes.push("Associated .rar, .zip, .7z, .tar, .tar.gz, and .gz files.".into());
    }

    if opts.start_menu {
        emit(0.88, "Creating Start Menu shortcut…");
        if let Ok(appdata) = std::env::var("APPDATA") {
            let sm = PathBuf::from(appdata)
                .join(r"Microsoft\Windows\Start Menu\Programs\OpenRAR");
            let _ = fs::create_dir_all(&sm);
            create_lnk(
                &sm.join("OpenRAR.lnk"),
                &dest.join("openrar.exe"),
                &dest.join("openrar.ico"),
                "OpenRAR Archive Manager",
            );
            create_lnk(
                &sm.join("Uninstall OpenRAR.lnk"),
                &dest.join("Uninstall.exe"),
                &dest.join("openrar.ico"),
                "Uninstall OpenRAR",
            );
            notes.push("Added OpenRAR to Start Menu.".into());
        }
    }

    if opts.desktop_shortcut {
        if let Ok(home) = std::env::var("USERPROFILE") {
            let lnk = PathBuf::from(home).join("Desktop").join("OpenRAR.lnk");
            create_lnk(
                &lnk,
                &dest.join("openrar.exe"),
                &dest.join("openrar.ico"),
                "OpenRAR Archive Manager",
            );
            notes.push("Created Desktop shortcut.".into());
        }
    }

    if opts.add_to_path {
        emit(0.92, "Adding openrar-cli to user PATH…");
        add_dir_to_user_path(&dest);
    }

    // Register in Windows Apps & Features (HKCU Uninstall key)
    emit(0.96, "Registering Apps & Features entry…");
    register_uninstall_entry(&dest)?;

    // Save initial auto-update setting if no settings.ini exists yet
    if let Ok(appdata) = std::env::var("APPDATA") {
        let cfg_path = PathBuf::from(appdata).join("OpenRAR").join("settings.ini");
        let default_repo = match option_env!("OPENRAR_UPDATE_REPO") {
            Some(v) if !v.is_empty() => v,
            _ => "MenukaDeshan/OpenRAR",
        };
        if !cfg_path.exists() {
            if let Some(p) = cfg_path.parent() {
                let _ = fs::create_dir_all(p);
            }
            let _ = fs::write(
                &cfg_path,
                format!(
                    "# OpenRAR Auto-Update Settings\nauto_check={}\nrepo={}\nfeed_url=\n",
                    opts.auto_updates, default_repo
                ),
            );
        } else if let Ok(existing) = fs::read_to_string(&cfg_path) {
            if existing.lines().any(|l| l.trim() == "repo=")
                && existing.lines().all(|l| !l.trim().starts_with("feed_url=http"))
            {
                let updated = existing
                    .lines()
                    .map(|l| {
                        if l.trim() == "repo=" {
                            format!("repo={default_repo}")
                        } else {
                            l.to_string()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
                    + "\n";
                let _ = fs::write(&cfg_path, updated);
            }
        }
    }

    emit(1.0, "Complete.");
    Ok(notes)
}

fn run_uninstall(dir: &Path, emit: &dyn Fn(f32, &str)) -> Result<Vec<String>, String> {
    emit(0.25, "Removing Windows 11 context menu & file associations…");
    reg_delete(r"HKCU\Software\Classes\*\shell\OpenRAR");
    reg_delete(r"HKCU\Software\Classes\Directory\shell\OpenRAR");
    reg_delete(r"HKCU\Software\Classes\OpenRAR.Archive");
    reg_delete(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenRAR");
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

    emit(0.6, "Removing shortcuts…");
    if let Ok(appdata) = std::env::var("APPDATA") {
        let _ = fs::remove_dir_all(
            PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\OpenRAR"),
        );
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        let _ = fs::remove_file(PathBuf::from(home).join("Desktop").join("OpenRAR.lnk"));
    }

    emit(0.85, "Cleaning up program files…");
    for file in [
        "openrar.exe",
        "openrar-cli.exe",
        "openrar_ext.dll",
        "openrar.ico",
        "OpenRARExtPackage.msix",
    ] {
        let _ = fs::remove_file(dir.join(file));
    }
    let _ = fs::remove_dir_all(dir.join("shell_pkg"));

    emit(1.0, "Uninstalled.");
    Ok(vec![
        "Removed context menus, file associations, and shortcuts.".into(),
        format!("Cleaned up {}.", dir.display()),
    ])
}

fn reg_add(key: &str, name: Option<&str>, data: &str) -> Result<(), String> {
    let mut cmd = hidden_cmd("reg");
    cmd.arg("add").arg(key);
    match name {
        Some(n) => {
            cmd.arg("/v").arg(n);
        }
        None => {
            cmd.arg("/ve");
        }
    }
    cmd.args(["/t", "REG_SZ", "/d", data, "/f"]);
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}

fn reg_delete(key: &str) {
    let _ = hidden_cmd("reg").args(["delete", key, "/f"]).output();
}

const NON_ARCHIVE_APPLIES_TO: &str = r#"NOT System.FileExtension:=".rar" AND NOT System.FileExtension:=".zip" AND NOT System.FileExtension:=".7z" AND NOT System.FileExtension:=".tar" AND NOT System.FileExtension:=".tgz" AND NOT System.FileExtension:=".gz""#;

fn refresh_shell_icons() {
    let _ = hidden_cmd("ie4uinit.exe").arg("-show").output();
    let _ = hidden_cmd("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "Add-Type -Namespace Win32 -Name Shell -MemberDefinition '[System.Runtime.InteropServices.DllImport(\"shell32.dll\")] public static extern void SHChangeNotify(int wEventId, uint uFlags, System.IntPtr dwItem1, System.IntPtr dwItem2);'; [Win32.Shell]::SHChangeNotify(0x08000000, 0, [System.IntPtr]::Zero, [System.IntPtr]::Zero)",
        ])
        .output();
}

fn install_hkcu_context_menu(dir: &Path) -> Result<(), String> {
    let exe = dir.join("openrar.exe").display().to_string();
    let ico = dir.join("openrar.ico").display().to_string();

    // Remove legacy/duplicate dropdown keys first so only one OpenRAR menu ever appears.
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

    // 1. Non-archive files: single OpenRAR dropdown (excluded on archive extensions via AppliesTo)
    let file_scope = r"HKCU\Software\Classes\*\shell\OpenRAR";
    reg_add(file_scope, Some("MUIVerb"), "OpenRAR")?;
    reg_add(file_scope, Some("Icon"), &ico)?;
    reg_add(file_scope, Some("SubCommands"), "")?;
    reg_add(file_scope, Some("AppliesTo"), NON_ARCHIVE_APPLIES_TO)?;
    for (sub, label, args) in [
        ("01_add_archive", "Add to archive...", "--add \"%1\""),
        ("02_quick_zip", "Add to ZIP here", "--quick-zip \"%1\""),
        ("03_quick_7z", "Add to 7Z here", "--quick-7z \"%1\""),
    ] {
        let k = format!(r"{file_scope}\shell\{sub}");
        reg_add(&k, Some("MUIVerb"), label)?;
        reg_add(&k, Some("Icon"), &ico)?;
        reg_add(&format!(r"{k}\command"), None, &format!("\"{exe}\" {args}"))?;
    }

    // 2. Folders: single OpenRAR dropdown
    let dir_scope = r"HKCU\Software\Classes\Directory\shell\OpenRAR";
    reg_add(dir_scope, Some("MUIVerb"), "OpenRAR")?;
    reg_add(dir_scope, Some("Icon"), &ico)?;
    reg_add(dir_scope, Some("SubCommands"), "")?;
    for (sub, label, args) in [
        ("01_add_archive", "Add to archive...", "--add \"%1\""),
        ("02_quick_zip", "Add to ZIP here", "--quick-zip \"%1\""),
        ("03_quick_7z", "Add to 7Z here", "--quick-7z \"%1\""),
        ("04_open", "Open folder in OpenRAR", "\"%1\""),
    ] {
        let k = format!(r"{dir_scope}\shell\{sub}");
        reg_add(&k, Some("MUIVerb"), label)?;
        reg_add(&k, Some("Icon"), &ico)?;
        reg_add(&format!(r"{k}\command"), None, &format!("\"{exe}\" {args}"))?;
    }

    // 3. Archive files: ONE combined OpenRAR dropdown (Extract + Open + Test + Add)
    for ext in ARCHIVE_EXTS {
        let base = format!(r"HKCU\Software\Classes\SystemFileAssociations\{ext}\shell\OpenRAR");
        reg_add(&base, Some("MUIVerb"), "OpenRAR")?;
        reg_add(&base, Some("Icon"), &ico)?;
        reg_add(&base, Some("SubCommands"), "")?;

        for (sub, label, args) in [
            ("01_open", "Open with OpenRAR", "\"%1\""),
            ("02_extract_here", "Extract Here", "--extract-here \"%1\""),
            ("03_extract_folder", "Extract to subfolder", "--extract-folder \"%1\""),
            ("04_extract_to", "Extract files...", "--extract-dialog \"%1\""),
            ("05_test", "Test archive", "--test \"%1\""),
            ("06_add_archive", "Add to archive...", "--add \"%1\""),
            ("07_quick_zip", "Add to ZIP here", "--quick-zip \"%1\""),
            ("08_quick_7z", "Add to 7Z here", "--quick-7z \"%1\""),
        ] {
            let k = format!(r"{base}\shell\{sub}");
            reg_add(&k, Some("MUIVerb"), label)?;
            reg_add(&k, Some("Icon"), &ico)?;
            reg_add(&format!(r"{k}\command"), None, &format!("\"{exe}\" {args}"))?;
        }
    }

    refresh_shell_icons();
    Ok(())
}

fn register_win11_sparse(dir: &Path) -> (bool, String) {
    let manifest = dir.join("shell_pkg").join("AppxManifest.xml");
    let msix = dir.join("OpenRARExtPackage.msix");
    let ps = if manifest.is_file() {
        format!(
            "Get-AppxPackage -Name 'OpenRAR.ShellExtension' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue; Add-AppxPackage -Register '{}' -ExternalLocation '{}'",
            manifest.display(),
            dir.display()
        )
    } else if msix.is_file() {
        format!(
            "Get-AppxPackage -Name 'OpenRAR.ShellExtension' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue; Add-AppxPackage -Path '{}' -ExternalLocation '{}'",
            msix.display(),
            dir.display()
        )
    } else {
        return (false, "Win11 package files not bundled".into());
    };

    match hidden_cmd("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &ps])
        .output()
    {
        Ok(o) if o.status.success() => (true, "OK".into()),
        _ => (
            false,
            "enable Windows Developer Mode to also pin OpenRAR above 'Show more options'".into(),
        ),
    }
}

fn register_file_assoc(dir: &Path) -> Result<(), String> {
    let exe = dir.join("openrar.exe").display().to_string();
    let ico = format!("{},0", dir.join("openrar.ico").display());
    reg_add(r"HKCU\Software\Classes\OpenRAR.Archive", None, "OpenRAR Archive")?;
    reg_add(r"HKCU\Software\Classes\OpenRAR.Archive\DefaultIcon", None, &ico)?;
    reg_add(
        r"HKCU\Software\Classes\OpenRAR.Archive\shell\open\command",
        None,
        &format!("\"{exe}\" \"%1\""),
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

fn register_uninstall_entry(dir: &Path) -> Result<(), String> {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenRAR";
    let uninst = format!(
        "\"{}\" --uninstall --install-dir \"{}\"",
        dir.join("Uninstall.exe").display(),
        dir.display()
    );
    reg_add(key, Some("DisplayName"), "OpenRAR")?;
    reg_add(key, Some("DisplayVersion"), VERSION)?;
    reg_add(key, Some("Publisher"), "OpenRAR")?;
    reg_add(key, Some("InstallLocation"), &dir.display().to_string())?;
    reg_add(key, Some("DisplayIcon"), &dir.join("openrar.ico").display().to_string())?;
    reg_add(key, Some("UninstallString"), &uninst)?;
    Ok(())
}

fn create_lnk(lnk_path: &Path, target: &Path, icon: &Path, desc: &str) {
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; $s = $ws.CreateShortcut('{}'); $s.TargetPath = '{}'; $s.IconLocation = '{},0'; $s.Description = '{}'; $s.Save()",
        lnk_path.display(),
        target.display(),
        icon.display(),
        desc
    );
    let _ = hidden_cmd("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .output();
}

fn add_dir_to_user_path(dir: &Path) {
    let dir_s = dir.display().to_string();
    let script = format!(
        "$p = [Environment]::GetEnvironmentVariable('Path', 'User'); if (-not $p) {{ $p = '' }}; $parts = $p -split ';'; if ($parts -notcontains '{dir_s}') {{ $newP = if ($p) {{ \"$p;{dir_s}\" }} else {{ '{dir_s}' }}; [Environment]::SetEnvironmentVariable('Path', $newP, 'User') }}"
    );
    let _ = hidden_cmd("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .output();
}

fn apply_fluent_light(ctx: &egui::Context) {
    let mut v = egui::Visuals::light();
    v.panel_fill = Color32::from_rgb(243, 246, 250);
    v.window_fill = Color32::WHITE;
    v.widgets.inactive.corner_radius = CornerRadius::same(7);
    v.widgets.hovered.corner_radius = CornerRadius::same(7);
    v.widgets.active.corner_radius = CornerRadius::same(7);
    ctx.set_visuals(v);
}

fn window_icon() -> egui::IconData {
    if let Ok(img) = image::load_from_memory(LOGO_PNG) {
        let r = img.resize_exact(64, 64, FilterType::Lanczos3).to_rgba8();
        return egui::IconData {
            rgba: r.into_raw(),
            width: 64,
            height: 64,
        };
    }
    egui::IconData {
        rgba: vec![0u8; 32 * 32 * 4],
        width: 32,
        height: 32,
    }
}

fn parse_mode() -> SetupMode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir_arg = args
        .windows(2)
        .find(|w| w[0] == "--install-dir")
        .map(|w| PathBuf::from(&w[1]));

    if args.iter().any(|a| a == "--uninstall") {
        let dir = dir_arg.unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| PathBuf::from("."))
        });
        return SetupMode::Uninstall(dir);
    }
    if args.iter().any(|a| a == "--update") {
        let dir = dir_arg.unwrap_or_else(|| {
            std::env::var("LOCALAPPDATA")
                .map(|l| PathBuf::from(l).join("Programs").join("OpenRAR"))
                .unwrap_or_else(|_| PathBuf::from("."))
        });
        return SetupMode::Update(dir);
    }
    SetupMode::Install
}

fn main() -> eframe::Result {
    let mode = parse_mode();
    let title = match mode {
        SetupMode::Uninstall(_) => "Uninstall OpenRAR".to_string(),
        _ => format!("OpenRAR {VERSION} Setup"),
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_icon(Arc::new(window_icon()))
            .with_inner_size([520.0, 445.0])
            .with_resizable(false),
        ..Default::default()
    };

    eframe::run_native(
        "OpenRAR Setup",
        options,
        Box::new(move |cc| Ok(Box::new(SetupApp::new(cc, mode)))),
    )
}
