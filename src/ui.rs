use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Instant, UNIX_EPOCH};

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
};
use walkdir::WalkDir;

use crate::archive::{
    create_archive_with_control, delete_zip_entries, extract_archive_with_control, file_sha256,
    file_type_label, inspect_archive, read_entry_bytes, repair_zip, test_archive_with_control,
    ArchiveError, ArchiveFormat, ArchiveInfo, CompressionLevel, CreateFormat, CreateReport,
    ExtractReport, ProgressUpdate, RepairReport, TaskControl, TestReport,
};
use crate::format::{format_bytes, format_savings, format_unix_timestamp};
use crate::icons::{load_logo_texture, paint_file_icon, paint_toolbar_icon, paint_ui_icon, FileIcon, ToolbarIcon, UiIcon};
use crate::shell::{
    default_favorites, install_context_menu, list_drives, open_with_default_app,
    shell_integration_status, uninstall_context_menu, ShellIntegrationStatus,
};
use crate::updater::{
    check_for_updates, download_update, launch_update_installer, load_settings, save_settings,
    UpdateCheckOutcome, UpdateInfo, UpdateSettings, APP_VERSION,
};

#[derive(Debug, Clone)]
pub enum LaunchAction {
    OpenDefault,
    OpenPath(PathBuf),
    AddDialog(Vec<PathBuf>),
    QuickZip(Vec<PathBuf>),
    Quick7z(Vec<PathBuf>),
    ExtractDialog(PathBuf),
    ExtractHere(PathBuf),
    ExtractSubfolder(PathBuf),
    TestArchive(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortColumn {
    Name,
    Modified,
    Type,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    List,
    Grid,
}

#[derive(Debug, Clone)]
enum BrowserLocation {
    Local(PathBuf),
    Archive {
        parent_dir: PathBuf,
        info: ArchiveInfo,
        inner_dir: String,
    },
}

#[derive(Debug, Clone)]
struct BrowserRow {
    id: String,
    name: String,
    is_parent: bool,
    is_dir: bool,
    is_archive: bool,
    size: u64,
    packed_size: Option<u64>,
    type_label: String,
    modified: Option<String>,
    encrypted: bool,
    icon: FileIcon,
    disk_path: Option<PathBuf>,
}

#[derive(Debug)]
enum WorkerEvent {
    Progress(ProgressUpdate),
    Inspected {
        parent_dir: PathBuf,
        res: Result<ArchiveInfo, ArchiveError>,
        auto_extract_dialog: bool,
    },
    Extracted(Result<ExtractReport, ArchiveError>),
    Tested(Result<TestReport, ArchiveError>),
    Created(Result<CreateReport, ArchiveError>),
    Repaired(Result<RepairReport, ArchiveError>),
    Viewed {
        title: String,
        source_path: PathBuf,
        entry_path: Option<String>,
        res: Result<(Vec<u8>, bool), ArchiveError>,
    },
    InfoReady(InfoData),
    UpdateChecked {
        silent: bool,
        res: Result<UpdateCheckOutcome, String>,
    },
    UpdateDownloaded(Result<PathBuf, String>),
}

#[derive(Debug, Clone)]
struct ActiveTask {
    title: String,
    destination: String,
    name: String,
    started_at: Instant,
    control: TaskControl,
    progress: Option<ProgressUpdate>,
    minimized: bool,
}

#[derive(Debug, Clone)]
enum PendingPasswordAction {
    Inspect {
        path: PathBuf,
        parent_dir: PathBuf,
        auto_extract_dialog: bool,
    },
    Extract {
        archive: PathBuf,
        dest: PathBuf,
        selected: Option<HashSet<String>>,
        overwrite: bool,
    },
    Test(PathBuf),
    View {
        archive: PathBuf,
        entry_path: String,
    },
}

#[derive(Debug, Clone)]
struct ExtractModal {
    archive_path: PathBuf,
    dest: String,
    create_subfolder: bool,
    overwrite: bool,
    only_selected: bool,
    password: String,
    show_password: bool,
}

#[derive(Debug, Clone)]
struct CreateModal {
    sources: Vec<PathBuf>,
    output_path: String,
    format: CreateFormat,
    level: CompressionLevel,
}

#[derive(Debug, Clone)]
struct PasswordModal {
    action: PendingPasswordAction,
    password: String,
    error: Option<String>,
}

#[derive(Debug, Clone)]
struct ViewerModal {
    title: String,
    source_path: PathBuf,
    entry_path: Option<String>,
    text: Option<String>,
    byte_len: usize,
    truncated: bool,
}

#[derive(Debug, Clone)]
struct FindResult {
    display: String,
    is_dir: bool,
    size: u64,
    disk_path: Option<PathBuf>,
    archive_entry: Option<String>,
}

#[derive(Debug, Clone)]
struct FindModal {
    query: String,
    results: Vec<FindResult>,
    searched: bool,
}

#[derive(Debug, Clone)]
struct InfoData {
    title: String,
    location: String,
    kind: String,
    files: usize,
    folders: usize,
    unpacked: u64,
    packed: Option<u64>,
    encrypted: bool,
    sha256: Option<String>,
}

#[derive(Debug, Clone)]
struct DeleteModal {
    is_archive: bool,
    archive_path: Option<PathBuf>,
    items: Vec<String>,
    disk_paths: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
struct WizardModal {
    mode_unpack: bool,
}

#[derive(Debug, Clone)]
enum ToastKind {
    Success,
    Error,
}

#[derive(Debug, Clone)]
struct Toast {
    kind: ToastKind,
    text: String,
}

#[derive(Clone, Copy)]
struct Palette {
    canvas: Color32,
    surface: Color32,
    zebra: Color32,
    hover: Color32,
    selected: Color32,
    border: Color32,
    divider: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    accent_text: Color32,
    progress_track: Color32,
    success: Color32,
    danger: Color32,
}

impl Palette {
    fn light() -> Self {
        Self {
            canvas: Color32::from_rgb(243, 246, 250),
            surface: Color32::WHITE,
            zebra: Color32::from_rgb(248, 250, 252),
            hover: Color32::from_rgb(238, 244, 252),
            selected: Color32::from_rgb(214, 231, 255),
            border: Color32::from_rgb(226, 232, 240),
            divider: Color32::from_rgb(220, 226, 234),
            text: Color32::from_rgb(24, 34, 48),
            muted: Color32::from_rgb(100, 116, 139),
            accent: Color32::from_rgb(0, 120, 212),
            accent_text: Color32::WHITE,
            progress_track: Color32::from_rgb(229, 236, 246),
            success: Color32::from_rgb(16, 185, 129),
            danger: Color32::from_rgb(220, 38, 38),
        }
    }

    fn dark() -> Self {
        Self {
            canvas: Color32::from_rgb(18, 21, 28),
            surface: Color32::from_rgb(25, 29, 38),
            zebra: Color32::from_rgb(30, 35, 46),
            hover: Color32::from_rgb(37, 43, 56),
            selected: Color32::from_rgb(30, 58, 95),
            border: Color32::from_rgb(46, 53, 68),
            divider: Color32::from_rgb(46, 53, 68),
            text: Color32::from_rgb(234, 238, 245),
            muted: Color32::from_rgb(140, 152, 172),
            accent: Color32::from_rgb(56, 148, 248),
            accent_text: Color32::WHITE,
            progress_track: Color32::from_rgb(40, 47, 62),
            success: Color32::from_rgb(52, 211, 153),
            danger: Color32::from_rgb(248, 113, 113),
        }
    }
}

pub struct OpenRarApp {
    dark_mode: bool,
    view_mode: ViewMode,
    location: BrowserLocation,
    local_rows: Vec<BrowserRow>,
    back_stack: Vec<PathBuf>,
    forward_stack: Vec<PathBuf>,
    editing_address: bool,
    address_input: String,
    search_filter: String,
    selected: HashSet<String>,
    sort_col: SortColumn,
    sort_asc: bool,
    favorites: Vec<(String, PathBuf)>,
    archive_password: Option<String>,
    shell_status: ShellIntegrationStatus,
    update_settings: UpdateSettings,
    update_available: Option<UpdateInfo>,
    update_rx: Option<Receiver<WorkerEvent>>,
    show_update_modal: bool,
    update_status_msg: Option<String>,

    // Worker & Progress popup
    worker_rx: Option<Receiver<WorkerEvent>>,
    active_task: Option<ActiveTask>,
    pending_extract_archive: Option<PathBuf>,
    pending_extract_dest: Option<PathBuf>,
    pending_extract_selected: Option<HashSet<String>>,
    pending_extract_overwrite: bool,
    pending_test_archive: Option<PathBuf>,
    pending_view_target: Option<(PathBuf, String)>,

    // Modals
    extract_modal: Option<ExtractModal>,
    create_modal: Option<CreateModal>,
    password_modal: Option<PasswordModal>,
    viewer_modal: Option<ViewerModal>,
    find_modal: Option<FindModal>,
    info_modal: Option<InfoData>,
    delete_modal: Option<DeleteModal>,
    wizard_modal: Option<WizardModal>,
    show_shell_modal: bool,
    show_about_modal: bool,
    logo_texture: Option<egui::TextureHandle>,
    toast: Option<Toast>,
}

impl OpenRarApp {
    pub fn new(cc: &eframe::CreationContext<'_>, launch: LaunchAction) -> Self {
        let favorites = default_favorites();
        let start_dir = favorites
            .iter()
            .find(|(n, _)| n == "Downloads")
            .or_else(|| favorites.first())
            .map(|(_, p)| p.clone())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| if cfg!(windows) { PathBuf::from("C:\\") } else { PathBuf::from("/") });

        let mut app = Self {
            dark_mode: false, // Fluent Light default matching the clean Windows 11 design
            view_mode: ViewMode::List,
            location: BrowserLocation::Local(start_dir.clone()),
            local_rows: Vec::new(),
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            editing_address: false,
            address_input: start_dir.display().to_string(),
            search_filter: String::new(),
            selected: HashSet::new(),
            sort_col: SortColumn::Name,
            sort_asc: true,
            favorites,
            archive_password: None,
            shell_status: shell_integration_status(),
            update_settings: load_settings(),
            update_available: None,
            update_rx: None,
            show_update_modal: false,
            update_status_msg: None,
            worker_rx: None,
            active_task: None,
            pending_extract_archive: None,
            pending_extract_dest: None,
            pending_extract_selected: None,
            pending_extract_overwrite: true,
            pending_test_archive: None,
            pending_view_target: None,
            extract_modal: None,
            create_modal: None,
            password_modal: None,
            viewer_modal: None,
            find_modal: None,
            info_modal: None,
            delete_modal: None,
            wizard_modal: None,
            show_shell_modal: false,
            show_about_modal: false,
            logo_texture: load_logo_texture(&cc.egui_ctx),
            toast: None,
        };
        app.apply_theme(&cc.egui_ctx);
        app.reload_local_dir(&start_dir);

        match launch {
            LaunchAction::OpenDefault => {}
            LaunchAction::OpenPath(p) => {
                if p.is_dir() {
                    app.navigate_local(p, false);
                } else if ArchiveFormat::detect(&p).is_some() {
                    let parent = p.parent().unwrap_or(&start_dir).to_path_buf();
                    app.navigate_local(parent.clone(), false);
                    app.start_inspect(&cc.egui_ctx, p, parent, None, false);
                } else if let Some(parent) = p.parent() {
                    app.navigate_local(parent.to_path_buf(), false);
                }
            }
            LaunchAction::AddDialog(sources) => {
                if let Some(parent) = sources.first().and_then(|s| s.parent()) {
                    app.navigate_local(parent.to_path_buf(), false);
                }
                app.open_create_modal_with(sources);
            }
            LaunchAction::QuickZip(srcs) => {
                if let Some(first) = srcs.first() {
                    if let Some(parent) = first.parent() {
                        app.navigate_local(parent.to_path_buf(), false);
                        let stem = first
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "archive".into());
                        let out = parent.join(format!("{stem}.zip"));
                        app.start_create(
                            &cc.egui_ctx,
                            srcs,
                            out,
                            CreateFormat::Zip,
                            CompressionLevel::Normal,
                        );
                    }
                }
            }
            LaunchAction::Quick7z(srcs) => {
                if let Some(first) = srcs.first() {
                    if let Some(parent) = first.parent() {
                        app.navigate_local(parent.to_path_buf(), false);
                        let stem = first
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "archive".into());
                        let out = parent.join(format!("{stem}.7z"));
                        app.start_create(
                            &cc.egui_ctx,
                            srcs,
                            out,
                            CreateFormat::SevenZ,
                            CompressionLevel::Normal,
                        );
                    }
                }
            }
            LaunchAction::ExtractDialog(arch) => {
                let parent = arch.parent().unwrap_or(&start_dir).to_path_buf();
                app.navigate_local(parent.clone(), false);
                app.start_inspect(&cc.egui_ctx, arch, parent, None, true);
            }
            LaunchAction::ExtractHere(arch) => {
                let parent = arch.parent().unwrap_or(&start_dir).to_path_buf();
                app.navigate_local(parent.clone(), false);
                app.start_extract(&cc.egui_ctx, arch, parent, None, None, true);
            }
            LaunchAction::ExtractSubfolder(arch) => {
                let parent = arch.parent().unwrap_or(&start_dir).to_path_buf();
                app.navigate_local(parent.clone(), false);
                let stem = arch
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "extracted".into());
                app.start_extract(&cc.egui_ctx, arch, parent.join(stem), None, None, true);
            }
            LaunchAction::TestArchive(arch) => {
                let parent = arch.parent().unwrap_or(&start_dir).to_path_buf();
                app.navigate_local(parent, false);
                app.start_test(&cc.egui_ctx, arch, None);
            }
        }

        if app.update_settings.auto_check
            && (!app.update_settings.repo.is_empty() || !app.update_settings.feed_url.is_empty())
        {
            app.start_update_check(&cc.egui_ctx, true);
        }

        app
    }

    fn palette(&self) -> Palette {
        if self.dark_mode {
            Palette::dark()
        } else {
            Palette::light()
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        let p = self.palette();
        let mut visuals = if self.dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };

        visuals.panel_fill = p.canvas;
        visuals.window_fill = p.surface;
        visuals.window_stroke = Stroke::new(1.0, p.border);
        visuals.window_corner_radius = CornerRadius::same(12);
        visuals.extreme_bg_color = p.surface;
        visuals.selection.bg_fill = p.selected;
        visuals.selection.stroke = Stroke::new(1.0, p.accent);
        visuals.override_text_color = Some(p.text);

        visuals.widgets.noninteractive.bg_fill = p.surface;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(7);

        visuals.widgets.inactive.bg_fill = p.surface;
        visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

        visuals.widgets.hovered.bg_fill = p.hover;
        visuals.widgets.hovered.weak_bg_fill = p.hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.border);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

        visuals.widgets.active.bg_fill = p.selected;
        visuals.widgets.active.weak_bg_fill = p.selected;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.text);
        visuals.widgets.active.corner_radius = CornerRadius::same(7);

        ctx.set_visuals(visuals);

        let mut style = (*ctx.global_style()).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(11.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        ctx.set_global_style(style);
    }

    fn is_busy(&self) -> bool {
        self.worker_rx.is_some()
    }

    fn set_toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.toast = Some(Toast {
            kind,
            text: text.into(),
        });
    }

    fn current_local_dir(&self) -> PathBuf {
        match &self.location {
            BrowserLocation::Local(d) => d.clone(),
            BrowserLocation::Archive { parent_dir, .. } => parent_dir.clone(),
        }
    }

    fn current_archive_info(&self) -> Option<&ArchiveInfo> {
        match &self.location {
            BrowserLocation::Archive { info, .. } => Some(info),
            BrowserLocation::Local(_) => None,
        }
    }

    fn selected_single_archive_on_disk(&self) -> Option<PathBuf> {
        if let BrowserLocation::Local(_) = &self.location {
            if self.selected.len() == 1 {
                let id = self.selected.iter().next()?;
                let p = PathBuf::from(id);
                if p.is_file() && ArchiveFormat::detect(&p).is_some() {
                    return Some(p);
                }
            }
        }
        None
    }

    fn active_or_selected_archive(&self) -> Option<PathBuf> {
        self.current_archive_info()
            .map(|i| i.path.clone())
            .or_else(|| self.selected_single_archive_on_disk())
    }

    fn reload_local_dir(&mut self, dir: &Path) {
        let mut rows = Vec::new();
        if let Ok(read_dir) = fs::read_dir(dir) {
            for entry in read_dir.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                let meta = entry.metadata().ok();
                let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
                let size = if is_dir {
                    0
                } else {
                    meta.as_ref().map(|m| m.len()).unwrap_or(0)
                };
                let modified = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .and_then(|d| format_unix_timestamp(d.as_secs() as i64));
                let is_archive = !is_dir && ArchiveFormat::detect(&path).is_some();
                let icon = FileIcon::from_name(&name, is_dir);
                let type_label = file_type_label(&name, is_dir);

                rows.push(BrowserRow {
                    id: path.display().to_string(),
                    name,
                    is_parent: false,
                    is_dir,
                    is_archive,
                    size,
                    packed_size: None,
                    type_label,
                    modified,
                    encrypted: false,
                    icon,
                    disk_path: Some(path),
                });
            }
        }
        self.local_rows = rows;
    }

    fn navigate_local(&mut self, dir: PathBuf, record_history: bool) {
        if !dir.is_dir() {
            self.set_toast(ToastKind::Error, format!("Folder not found: {}", dir.display()));
            return;
        }
        if record_history {
            let prev = self.current_local_dir();
            if prev != dir {
                self.back_stack.push(prev);
                self.forward_stack.clear();
            }
        }
        self.location = BrowserLocation::Local(dir.clone());
        self.address_input = dir.display().to_string();
        self.editing_address = false;
        self.search_filter.clear();
        self.selected.clear();
        self.reload_local_dir(&dir);
    }

    fn refresh_current(&mut self, ctx: &egui::Context) {
        match self.location.clone() {
            BrowserLocation::Local(dir) => self.reload_local_dir(&dir),
            BrowserLocation::Archive {
                parent_dir, info, ..
            } => {
                let pw = self.archive_password.clone();
                self.start_inspect(ctx, info.path, parent_dir, pw, false);
            }
        }
    }

    fn go_back(&mut self) {
        if let BrowserLocation::Archive { parent_dir, .. } = self.location.clone() {
            self.navigate_local(parent_dir, false);
            return;
        }
        if let Some(prev) = self.back_stack.pop() {
            let cur = self.current_local_dir();
            self.forward_stack.push(cur);
            self.navigate_local(prev, false);
        }
    }

    fn go_forward(&mut self) {
        if let Some(next) = self.forward_stack.pop() {
            let cur = self.current_local_dir();
            self.back_stack.push(cur);
            self.navigate_local(next, false);
        }
    }

    fn go_up(&mut self) {
        match &mut self.location {
            BrowserLocation::Local(dir) => {
                if let Some(parent) = dir.parent().map(Path::to_path_buf) {
                    self.navigate_local(parent, true);
                }
            }
            BrowserLocation::Archive {
                parent_dir,
                inner_dir,
                ..
            } => {
                if inner_dir.is_empty() {
                    let parent = parent_dir.clone();
                    self.navigate_local(parent, false);
                } else if let Some(pos) = inner_dir.rfind('/') {
                    inner_dir.truncate(pos);
                    self.selected.clear();
                } else {
                    inner_dir.clear();
                    self.selected.clear();
                }
            }
        }
    }

    fn start_inspect(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        parent_dir: PathBuf,
        password: Option<String>,
        auto_extract_dialog: bool,
    ) {
        if self.is_busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx_c = ctx.clone();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        self.worker_rx = Some(rx);
        self.archive_password = password.clone();
        self.active_task = Some(ActiveTask {
            title: "Opening Archive…".into(),
            destination: parent_dir.display().to_string(),
            name,
            started_at: Instant::now(),
            control: TaskControl::new(),
            progress: None,
            minimized: true,
        });

        thread::spawn(move || {
            let res = inspect_archive(&path, password.as_deref());
            let _ = tx.send(WorkerEvent::Inspected {
                parent_dir,
                res,
                auto_extract_dialog,
            });
            ctx_c.request_repaint();
        });
    }

    fn start_extract(
        &mut self,
        ctx: &egui::Context,
        archive_path: PathBuf,
        dest: PathBuf,
        selected: Option<HashSet<String>>,
        password: Option<String>,
        overwrite: bool,
    ) {
        if self.is_busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx_c = ctx.clone();
        let control = TaskControl::new();
        let control_w = control.clone();
        let name = archive_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| archive_path.display().to_string());

        self.worker_rx = Some(rx);
        self.pending_extract_archive = Some(archive_path.clone());
        self.pending_extract_dest = Some(dest.clone());
        self.pending_extract_selected = selected.clone();
        self.pending_extract_overwrite = overwrite;
        self.active_task = Some(ActiveTask {
            title: "Extracting…".into(),
            destination: dest.display().to_string(),
            name,
            started_at: Instant::now(),
            control,
            progress: None,
            minimized: false,
        });

        thread::spawn(move || {
            let tx_p = tx.clone();
            let ctx_p = ctx_c.clone();
            let res = extract_archive_with_control(
                &archive_path,
                &dest,
                selected.as_ref(),
                password.as_deref(),
                overwrite,
                &control_w,
                move |p| {
                    let _ = tx_p.send(WorkerEvent::Progress(p));
                    ctx_p.request_repaint();
                },
            );
            let _ = tx.send(WorkerEvent::Extracted(res));
            ctx_c.request_repaint();
        });
    }

    fn start_test(&mut self, ctx: &egui::Context, archive_path: PathBuf, password: Option<String>) {
        if self.is_busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx_c = ctx.clone();
        let control = TaskControl::new();
        let control_w = control.clone();
        let name = archive_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| archive_path.display().to_string());

        self.worker_rx = Some(rx);
        self.pending_test_archive = Some(archive_path.clone());
        self.active_task = Some(ActiveTask {
            title: "Testing Integrity…".into(),
            destination: "In-memory verification".into(),
            name,
            started_at: Instant::now(),
            control,
            progress: None,
            minimized: false,
        });

        thread::spawn(move || {
            let tx_p = tx.clone();
            let ctx_p = ctx_c.clone();
            let res = test_archive_with_control(&archive_path, password.as_deref(), &control_w, move |p| {
                let _ = tx_p.send(WorkerEvent::Progress(p));
                ctx_p.request_repaint();
            });
            let _ = tx.send(WorkerEvent::Tested(res));
            ctx_c.request_repaint();
        });
    }

    fn start_create(
        &mut self,
        ctx: &egui::Context,
        sources: Vec<PathBuf>,
        output: PathBuf,
        format: CreateFormat,
        level: CompressionLevel,
    ) {
        if self.is_busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx_c = ctx.clone();
        let control = TaskControl::new();
        let control_w = control.clone();
        let dest_dir = output
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| ".".into());
        let name = output
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| output.display().to_string());

        self.worker_rx = Some(rx);
        self.active_task = Some(ActiveTask {
            title: "Compressing…".into(),
            destination: dest_dir,
            name,
            started_at: Instant::now(),
            control,
            progress: None,
            minimized: false,
        });

        thread::spawn(move || {
            let tx_p = tx.clone();
            let ctx_p = ctx_c.clone();
            let res = create_archive_with_control(
                &sources,
                &output,
                format,
                level,
                &control_w,
                move |p| {
                    let _ = tx_p.send(WorkerEvent::Progress(p));
                    ctx_p.request_repaint();
                },
            );
            let _ = tx.send(WorkerEvent::Created(res));
            ctx_c.request_repaint();
        });
    }

    fn start_repair(&mut self, ctx: &egui::Context, archive_path: PathBuf) {
        if self.is_busy() {
            return;
        }
        let stem = archive_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "archive".into());
        let output = archive_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!("rebuilt_{stem}.zip"));

        let (tx, rx) = mpsc::channel();
        let ctx_c = ctx.clone();
        let control = TaskControl::new();
        let control_w = control.clone();
        self.worker_rx = Some(rx);
        self.active_task = Some(ActiveTask {
            title: "Repairing Archive…".into(),
            destination: output.display().to_string(),
            name: archive_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            started_at: Instant::now(),
            control,
            progress: None,
            minimized: false,
        });

        thread::spawn(move || {
            let tx_p = tx.clone();
            let ctx_p = ctx_c.clone();
            let res = repair_zip(&archive_path, &output, &control_w, move |p| {
                let _ = tx_p.send(WorkerEvent::Progress(p));
                ctx_p.request_repaint();
            });
            let _ = tx.send(WorkerEvent::Repaired(res));
            ctx_c.request_repaint();
        });
    }

    fn start_view_entry(
        &mut self,
        ctx: &egui::Context,
        archive_path: PathBuf,
        entry_path: String,
        password: Option<String>,
    ) {
        if self.is_busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx_c = ctx.clone();
        self.worker_rx = Some(rx);
        self.pending_view_target = Some((archive_path.clone(), entry_path.clone()));
        self.active_task = Some(ActiveTask {
            title: "Loading Preview…".into(),
            destination: archive_path.display().to_string(),
            name: entry_path.clone(),
            started_at: Instant::now(),
            control: TaskControl::new(),
            progress: None,
            minimized: true,
        });

        thread::spawn(move || {
            let res = read_entry_bytes(&archive_path, &entry_path, password.as_deref(), 512 * 1024);
            let _ = tx.send(WorkerEvent::Viewed {
                title: entry_path.clone(),
                source_path: archive_path,
                entry_path: Some(entry_path),
                res,
            });
            ctx_c.request_repaint();
        });
    }

    fn start_view_local(&mut self, path: PathBuf) {
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        match fs::File::open(&path) {
            Ok(f) => {
                use std::io::Read;
                let max = 512 * 1024;
                let mut buf = Vec::new();
                let _ = f.take((max as u64) + 1).read_to_end(&mut buf);
                let truncated = buf.len() > max;
                if truncated {
                    buf.truncate(max);
                }
                let text = String::from_utf8(buf.clone()).ok();
                self.viewer_modal = Some(ViewerModal {
                    title,
                    source_path: path,
                    entry_path: None,
                    text,
                    byte_len: buf.len(),
                    truncated,
                });
            }
            Err(e) => self.set_toast(ToastKind::Error, format!("Cannot view file: {e}")),
        }
    }

    fn start_info(&mut self, ctx: &egui::Context) {
        if self.is_busy() {
            return;
        }
        let target_info = match &self.location {
            BrowserLocation::Archive { info, .. } => Some(info.clone()),
            BrowserLocation::Local(_) => None,
        };
        let selected_disk = self.selected_single_archive_on_disk();
        let current_dir = self.current_local_dir();

        if let Some(info) = target_info {
            let (tx, rx) = mpsc::channel();
            let ctx_c = ctx.clone();
            self.worker_rx = Some(rx);
            thread::spawn(move || {
                let sha = file_sha256(&info.path).ok();
                let data = InfoData {
                    title: info
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| info.path.display().to_string()),
                    location: info.path.display().to_string(),
                    kind: format!("{} Archive", info.format.label()),
                    files: info.file_count(),
                    folders: info.folder_count(),
                    unpacked: info.total_unpacked(),
                    packed: Some(info.file_size),
                    encrypted: info.has_encrypted,
                    sha256: sha,
                };
                let _ = tx.send(WorkerEvent::InfoReady(data));
                ctx_c.request_repaint();
            });
            return;
        }

        if let Some(arch_path) = selected_disk {
            let (tx, rx) = mpsc::channel();
            let ctx_c = ctx.clone();
            self.worker_rx = Some(rx);
            thread::spawn(move || {
                let sha = file_sha256(&arch_path).ok();
                let inspected = inspect_archive(&arch_path, None).ok();
                let size = fs::metadata(&arch_path).map(|m| m.len()).unwrap_or(0);
                let data = if let Some(info) = inspected {
                    InfoData {
                        title: arch_path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default(),
                        location: arch_path.display().to_string(),
                        kind: format!("{} Archive", info.format.label()),
                        files: info.file_count(),
                        folders: info.folder_count(),
                        unpacked: info.total_unpacked(),
                        packed: Some(info.file_size),
                        encrypted: info.has_encrypted,
                        sha256: sha,
                    }
                } else {
                    InfoData {
                        title: arch_path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default(),
                        location: arch_path.display().to_string(),
                        kind: "Archive".into(),
                        files: 0,
                        folders: 0,
                        unpacked: size,
                        packed: Some(size),
                        encrypted: false,
                        sha256: sha,
                    }
                };
                let _ = tx.send(WorkerEvent::InfoReady(data));
                ctx_c.request_repaint();
            });
            return;
        }

        // Info for selected local file or current folder
        let first_sel = self.selected.iter().next().map(PathBuf::from);
        if let Some(p) = first_sel.filter(|p| p.is_file()) {
            let (tx, rx) = mpsc::channel();
            let ctx_c = ctx.clone();
            self.worker_rx = Some(rx);
            thread::spawn(move || {
                let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let sha = if size <= 250 * 1024 * 1024 {
                    file_sha256(&p).ok()
                } else {
                    None
                };
                let _ = tx.send(WorkerEvent::InfoReady(InfoData {
                    title: name.clone(),
                    location: p.display().to_string(),
                    kind: file_type_label(&name, false),
                    files: 1,
                    folders: 0,
                    unpacked: size,
                    packed: None,
                    encrypted: false,
                    sha256: sha,
                }));
                ctx_c.request_repaint();
            });
        } else {
            let files = self.local_rows.iter().filter(|r| !r.is_dir).count();
            let folders = self.local_rows.iter().filter(|r| r.is_dir).count();
            let total_size: u64 = self.local_rows.iter().map(|r| r.size).sum();
            self.info_modal = Some(InfoData {
                title: current_dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| current_dir.display().to_string()),
                location: current_dir.display().to_string(),
                kind: "File Folder".into(),
                files,
                folders,
                unpacked: total_size,
                packed: None,
                encrypted: false,
                sha256: None,
            });
        }
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        let mut finished = false;
        let mut events = Vec::new();
        if let Some(rx) = &self.worker_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        for ev in events {
            match ev {
                WorkerEvent::Progress(p) => {
                    if let Some(task) = &mut self.active_task {
                        task.progress = Some(p);
                    }
                }
                WorkerEvent::Inspected {
                    parent_dir,
                    res,
                    auto_extract_dialog,
                } => {
                    finished = true;
                    match res {
                        Ok(info) => {
                            let arch_path = info.path.clone();
                            self.location = BrowserLocation::Archive {
                                parent_dir,
                                info,
                                inner_dir: String::new(),
                            };
                            self.address_input = arch_path.display().to_string();
                            self.search_filter.clear();
                            self.selected.clear();
                            if auto_extract_dialog {
                                self.open_extract_modal(arch_path, false);
                            }
                        }
                        Err(ArchiveError::PasswordRequired) | Err(ArchiveError::InvalidPassword) => {
                            let is_bad = matches!(res, Err(ArchiveError::InvalidPassword));
                            if let Some(task) = &self.active_task {
                                let arch_path = PathBuf::from(&task.destination).join(&task.name);
                                self.password_modal = Some(PasswordModal {
                                    action: PendingPasswordAction::Inspect {
                                        path: arch_path,
                                        parent_dir,
                                        auto_extract_dialog,
                                    },
                                    password: String::new(),
                                    error: if is_bad {
                                        Some("Incorrect password. Try again.".into())
                                    } else {
                                        None
                                    },
                                });
                            }
                        }
                        Err(e) => self.set_toast(ToastKind::Error, e.to_string()),
                    }
                }
                WorkerEvent::Extracted(res) => {
                    finished = true;
                    match res {
                        Ok(r) => {
                            self.set_toast(
                                ToastKind::Success,
                                format!(
                                    "Extracted {} files ({}) to {}",
                                    r.files_extracted,
                                    format_bytes(r.bytes_extracted),
                                    r.destination.display()
                                ),
                            );
                            if let BrowserLocation::Local(d) = self.location.clone() {
                                self.reload_local_dir(&d);
                            }
                        }
                        Err(ArchiveError::Cancelled) => {
                            self.set_toast(ToastKind::Error, "Extraction cancelled.");
                        }
                        Err(ArchiveError::PasswordRequired) | Err(ArchiveError::InvalidPassword) => {
                            let is_bad = matches!(res, Err(ArchiveError::InvalidPassword));
                            if let (Some(arch), Some(dest)) = (
                                self.pending_extract_archive.clone(),
                                self.pending_extract_dest.clone(),
                            ) {
                                self.password_modal = Some(PasswordModal {
                                    action: PendingPasswordAction::Extract {
                                        archive: arch,
                                        dest,
                                        selected: self.pending_extract_selected.clone(),
                                        overwrite: self.pending_extract_overwrite,
                                    },
                                    password: String::new(),
                                    error: if is_bad {
                                        Some("Incorrect password. Try again.".into())
                                    } else {
                                        None
                                    },
                                });
                            }
                        }
                        Err(e) => self.set_toast(ToastKind::Error, format!("Extract failed: {e}")),
                    }
                }
                WorkerEvent::Tested(res) => {
                    finished = true;
                    match res {
                        Ok(r) => self.set_toast(
                            ToastKind::Success,
                            format!(
                                "Integrity OK — {} files verified ({})",
                                r.files_verified,
                                format_bytes(r.bytes_verified)
                            ),
                        ),
                        Err(ArchiveError::Cancelled) => {
                            self.set_toast(ToastKind::Error, "Integrity test cancelled.");
                        }
                        Err(ArchiveError::PasswordRequired) | Err(ArchiveError::InvalidPassword) => {
                            let is_bad = matches!(res, Err(ArchiveError::InvalidPassword));
                            if let Some(arch) = self.pending_test_archive.clone() {
                                self.password_modal = Some(PasswordModal {
                                    action: PendingPasswordAction::Test(arch),
                                    password: String::new(),
                                    error: if is_bad {
                                        Some("Incorrect password. Try again.".into())
                                    } else {
                                        None
                                    },
                                });
                            }
                        }
                        Err(e) => self.set_toast(ToastKind::Error, format!("Test failed: {e}")),
                    }
                }
                WorkerEvent::Created(res) => {
                    finished = true;
                    match res {
                        Ok(r) => {
                            self.set_toast(
                                ToastKind::Success,
                                format!(
                                    "Created {} ({} files, {})",
                                    r.output_path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_default(),
                                    r.files_added,
                                    format_bytes(r.archive_size)
                                ),
                            );
                            if let BrowserLocation::Local(d) = self.location.clone() {
                                self.reload_local_dir(&d);
                            }
                        }
                        Err(ArchiveError::Cancelled) => {
                            self.set_toast(ToastKind::Error, "Compression cancelled.");
                        }
                        Err(e) => self.set_toast(ToastKind::Error, format!("Create failed: {e}")),
                    }
                }
                WorkerEvent::Repaired(res) => {
                    finished = true;
                    match res {
                        Ok(r) => {
                            self.set_toast(
                                ToastKind::Success,
                                format!(
                                    "Repaired archive saved to {} ({} recovered, {} skipped)",
                                    r.output_path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_default(),
                                    r.entries_recovered,
                                    r.entries_skipped
                                ),
                            );
                            if let BrowserLocation::Local(d) = self.location.clone() {
                                self.reload_local_dir(&d);
                            }
                        }
                        Err(ArchiveError::Cancelled) => {
                            self.set_toast(ToastKind::Error, "Repair cancelled.");
                        }
                        Err(e) => self.set_toast(ToastKind::Error, format!("Repair failed: {e}")),
                    }
                }
                WorkerEvent::Viewed {
                    title,
                    source_path,
                    entry_path,
                    res,
                } => {
                    finished = true;
                    match res {
                        Ok((bytes, truncated)) => {
                            let byte_len = bytes.len();
                            let text = String::from_utf8(bytes).ok();
                            self.viewer_modal = Some(ViewerModal {
                                title,
                                source_path,
                                entry_path,
                                text,
                                byte_len,
                                truncated,
                            });
                        }
                        Err(ArchiveError::PasswordRequired) | Err(ArchiveError::InvalidPassword) => {
                            let is_bad = matches!(res, Err(ArchiveError::InvalidPassword));
                            if let Some((arch, entry)) = self.pending_view_target.clone() {
                                self.password_modal = Some(PasswordModal {
                                    action: PendingPasswordAction::View {
                                        archive: arch,
                                        entry_path: entry,
                                    },
                                    password: String::new(),
                                    error: if is_bad {
                                        Some("Incorrect password. Try again.".into())
                                    } else {
                                        None
                                    },
                                });
                            }
                        }
                        Err(e) => self.set_toast(ToastKind::Error, format!("View failed: {e}")),
                    }
                }
                WorkerEvent::InfoReady(data) => {
                    finished = true;
                    self.info_modal = Some(data);
                }
                WorkerEvent::UpdateChecked { .. } => {}
                WorkerEvent::UpdateDownloaded(res) => {
                    finished = true;
                    match res {
                        Ok(installer) => match launch_update_installer(&installer) {
                            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                            Err(e) => self.set_toast(ToastKind::Error, e),
                        },
                        Err(e) => {
                            self.set_toast(ToastKind::Error, format!("Update download failed: {e}"))
                        }
                    }
                }
            }
        }

        if finished {
            self.worker_rx = None;
            self.active_task = None;
        } else if self.is_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        let mut upd_done = false;
        let mut upd_events = Vec::new();
        if let Some(urx) = &self.update_rx {
            while let Ok(ev) = urx.try_recv() {
                upd_events.push(ev);
            }
        }
        for ev in upd_events {
            if let WorkerEvent::UpdateChecked { silent, res } = ev {
                upd_done = true;
                match res {
                    Ok(UpdateCheckOutcome::Available(info)) => {
                        self.update_status_msg =
                            Some(format!("New version {} is available.", info.version));
                        self.update_available = Some(info);
                    }
                    Ok(UpdateCheckOutcome::UpToDate(v)) => {
                        self.update_status_msg = Some(format!("You are up to date (v{v})."));
                        if !silent {
                            self.set_toast(
                                ToastKind::Success,
                                format!("OpenRAR v{v} is up to date."),
                            );
                        }
                    }
                    Ok(UpdateCheckOutcome::NotConfigured) => {
                        self.update_status_msg =
                            Some("Set your GitHub repo (owner/repo) or feed URL below.".into());
                    }
                    Err(e) => {
                        self.update_status_msg = Some(format!("Update check failed: {e}"));
                        if !silent {
                            self.set_toast(ToastKind::Error, format!("Update check failed: {e}"));
                        }
                    }
                }
            }
        }
        if upd_done {
            self.update_rx = None;
        }
    }

    fn start_update_check(&mut self, ctx: &egui::Context, silent: bool) {
        if self.update_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx_c = ctx.clone();
        let cfg = self.update_settings.clone();
        self.update_rx = Some(rx);
        self.update_status_msg = Some("Checking for updates…".into());
        thread::spawn(move || {
            let res = check_for_updates(&cfg);
            let _ = tx.send(WorkerEvent::UpdateChecked { silent, res });
            ctx_c.request_repaint();
        });
    }

    fn start_update_download(&mut self, ctx: &egui::Context, info: UpdateInfo) {
        if self.is_busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx_c = ctx.clone();
        let control = TaskControl::new();
        let control_w = control.clone();
        self.worker_rx = Some(rx);
        self.show_update_modal = false;
        self.active_task = Some(ActiveTask {
            title: format!("Downloading OpenRAR {}…", info.version),
            destination: std::env::temp_dir().display().to_string(),
            name: format!(
                "OpenRAR-x64-{}-Setup.exe",
                info.version.trim_start_matches(['v', 'V'])
            ),
            started_at: Instant::now(),
            control,
            progress: None,
            minimized: false,
        });

        thread::spawn(move || {
            let tx_p = tx.clone();
            let ctx_p = ctx_c.clone();
            let res = download_update(&info, &control_w, move |p| {
                let _ = tx_p.send(WorkerEvent::Progress(p));
                ctx_p.request_repaint();
            });
            let _ = tx.send(WorkerEvent::UpdateDownloaded(res));
            ctx_c.request_repaint();
        });
    }

    fn open_archive_dialog(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open Archive")
            .add_filter("Archives", ArchiveFormat::supported_extensions())
            .add_filter("All Files", &["*"])
            .pick_file()
        {
            let parent = path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.current_local_dir());
            self.start_inspect(ctx, path, parent, None, false);
        }
    }

    fn open_extract_modal(&mut self, archive_path: PathBuf, only_selected: bool) {
        let default_dest = archive_path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| self.current_local_dir().display().to_string());
        let has_enc = self.current_archive_info().is_some_and(|i| i.has_encrypted);
        self.extract_modal = Some(ExtractModal {
            archive_path,
            dest: default_dest,
            create_subfolder: true,
            overwrite: true,
            only_selected: only_selected
                && self.current_archive_info().is_some()
                && !self.selected.is_empty(),
            password: self.archive_password.clone().unwrap_or_default(),
            show_password: has_enc,
        });
    }

    fn open_create_modal_with(&mut self, sources: Vec<PathBuf>) {
        let default_output = if let Some(first) = sources.first() {
            let parent = first.parent().unwrap_or_else(|| Path::new("."));
            let stem = first
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "archive".into());
            parent.join(format!("{stem}.zip")).display().to_string()
        } else {
            self.current_local_dir()
                .join("archive.zip")
                .display()
                .to_string()
        };
        self.create_modal = Some(CreateModal {
            sources,
            output_path: default_output,
            format: CreateFormat::Zip,
            level: CompressionLevel::Normal,
        });
    }

    fn trigger_add_action(&mut self) {
        if let BrowserLocation::Local(_) = &self.location {
            let picked: Vec<PathBuf> = self
                .selected
                .iter()
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .collect();
            self.open_create_modal_with(picked);
        } else {
            self.open_create_modal_with(Vec::new());
        }
    }

    fn trigger_extract_action(&mut self, ctx: &egui::Context) {
        if let Some(arch) = self.active_or_selected_archive() {
            let only_sel = self.current_archive_info().is_some() && !self.selected.is_empty();
            self.open_extract_modal(arch, only_sel);
        } else {
            // Let user pick an archive to extract
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Select Archive to Extract")
                .add_filter("Archives", ArchiveFormat::supported_extensions())
                .pick_file()
            {
                let parent = path
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| self.current_local_dir());
                self.start_inspect(ctx, path, parent, None, true);
            }
        }
    }

    fn trigger_view_action(&mut self, ctx: &egui::Context) {
        match &self.location {
            BrowserLocation::Local(_) => {
                if let Some(first) = self.selected.iter().next().map(PathBuf::from) {
                    if first.is_file() {
                        self.start_view_local(first);
                    } else if first.is_dir() {
                        self.navigate_local(first, true);
                    }
                } else {
                    self.set_toast(ToastKind::Error, "Select a file to view.");
                }
            }
            BrowserLocation::Archive { info, .. } => {
                if let Some(entry_id) = self.selected.iter().next().cloned() {
                    if let Some(e) = info.entries.iter().find(|e| e.path == entry_id && !e.is_dir) {
                        let arch = info.path.clone();
                        let ep = e.path.clone();
                        let pw = self.archive_password.clone();
                        self.start_view_entry(ctx, arch, ep, pw);
                    } else {
                        self.set_toast(ToastKind::Error, "Select a file inside the archive to view.");
                    }
                } else {
                    self.set_toast(ToastKind::Error, "Select a file to view.");
                }
            }
        }
    }

    fn trigger_delete_action(&mut self) {
        if self.selected.is_empty() {
            self.set_toast(ToastKind::Error, "Select one or more items to delete.");
            return;
        }
        match &self.location {
            BrowserLocation::Local(_) => {
                let paths: Vec<PathBuf> = self.selected.iter().map(PathBuf::from).collect();
                let names: Vec<String> = paths
                    .iter()
                    .map(|p| {
                        p.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| p.display().to_string())
                    })
                    .collect();
                self.delete_modal = Some(DeleteModal {
                    is_archive: false,
                    archive_path: None,
                    items: names,
                    disk_paths: paths,
                });
            }
            BrowserLocation::Archive { info, .. } => {
                if info.format != ArchiveFormat::Zip {
                    self.set_toast(
                        ToastKind::Error,
                        "Deleting entries inside an archive is supported for ZIP files.",
                    );
                    return;
                }
                let items: Vec<String> = self.selected.iter().cloned().collect();
                self.delete_modal = Some(DeleteModal {
                    is_archive: true,
                    archive_path: Some(info.path.clone()),
                    items,
                    disk_paths: Vec::new(),
                });
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if dropped.is_empty() || self.is_busy() {
            return;
        }
        if let Some(modal) = &mut self.create_modal {
            for p in dropped {
                if !modal.sources.contains(&p) {
                    modal.sources.push(p);
                }
            }
            return;
        }
        if dropped.len() == 1 && dropped[0].is_file() && ArchiveFormat::detect(&dropped[0]).is_some()
        {
            let parent = dropped[0]
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.current_local_dir());
            self.start_inspect(ctx, dropped[0].clone(), parent, None, false);
        } else if dropped.len() == 1 && dropped[0].is_dir() {
            self.navigate_local(dropped[0].clone(), true);
        } else {
            self.open_create_modal_with(dropped);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.password_modal.is_some() {
                self.password_modal = None;
            } else if self.extract_modal.is_some() {
                self.extract_modal = None;
            } else if self.create_modal.is_some() {
                self.create_modal = None;
            } else if self.viewer_modal.is_some() {
                self.viewer_modal = None;
            } else if self.find_modal.is_some() {
                self.find_modal = None;
            } else if self.info_modal.is_some() {
                self.info_modal = None;
            } else if self.delete_modal.is_some() {
                self.delete_modal = None;
            } else if self.wizard_modal.is_some() {
                self.wizard_modal = None;
            } else if self.show_shell_modal {
                self.show_shell_modal = false;
            } else if self.show_about_modal {
                self.show_about_modal = false;
            } else if self.editing_address {
                self.editing_address = false;
            } else if !self.search_filter.is_empty() {
                self.search_filter.clear();
            } else {
                self.selected.clear();
            }
            return;
        }

        if typing || self.is_busy() {
            return;
        }

        let m = ctx.input(|i| i.modifiers);
        if m.command && ctx.input(|i| i.key_pressed(Key::O)) {
            self.open_archive_dialog(ctx);
        } else if m.command && ctx.input(|i| i.key_pressed(Key::N)) {
            self.trigger_add_action();
        } else if m.command && ctx.input(|i| i.key_pressed(Key::E)) {
            self.trigger_extract_action(ctx);
        } else if m.command && ctx.input(|i| i.key_pressed(Key::F)) {
            self.find_modal = Some(FindModal {
                query: String::new(),
                results: Vec::new(),
                searched: false,
            });
        } else if m.command && ctx.input(|i| i.key_pressed(Key::L)) {
            self.editing_address = true;
            self.address_input = match &self.location {
                BrowserLocation::Local(d) => d.display().to_string(),
                BrowserLocation::Archive { info, .. } => info.path.display().to_string(),
            };
        } else if ctx.input(|i| i.key_pressed(Key::F5)) {
            self.refresh_current(ctx);
        } else if ctx.input(|i| i.key_pressed(Key::Delete)) {
            self.trigger_delete_action();
        } else if ctx.input(|i| i.key_pressed(Key::Backspace))
            && self.extract_modal.is_none()
            && self.create_modal.is_none()
            && self.password_modal.is_none()
            && self.find_modal.is_none()
            && self.viewer_modal.is_none()
        {
            self.go_up();
        }
    }

    fn visible_rows(&self) -> Vec<BrowserRow> {
        let query = self.search_filter.trim().to_lowercase();
        let mut rows = match &self.location {
            BrowserLocation::Local(dir) => {
                let mut list: Vec<BrowserRow> = self
                    .local_rows
                    .iter()
                    .filter(|r| query.is_empty() || r.name.to_lowercase().contains(&query))
                    .cloned()
                    .collect();
                self.sort_rows(&mut list);
                if dir.parent().is_some() && query.is_empty() {
                    list.insert(
                        0,
                        BrowserRow {
                            id: "..".into(),
                            name: "..".into(),
                            is_parent: true,
                            is_dir: true,
                            is_archive: false,
                            size: 0,
                            packed_size: None,
                            type_label: "Parent folder".into(),
                            modified: None,
                            encrypted: false,
                            icon: FileIcon::ParentDir,
                            disk_path: None,
                        },
                    );
                }
                list
            }
            BrowserLocation::Archive {
                info, inner_dir, ..
            } => {
                let mut list = if !query.is_empty() {
                    info.entries
                        .iter()
                        .filter(|e| e.path.to_lowercase().contains(&query))
                        .map(|e| BrowserRow {
                            id: e.path.clone(),
                            name: e.path.clone(),
                            is_parent: false,
                            is_dir: e.is_dir,
                            is_archive: false,
                            size: e.size,
                            packed_size: e.packed_size,
                            type_label: file_type_label(&e.path, e.is_dir),
                            modified: e.modified.clone(),
                            encrypted: e.encrypted,
                            icon: FileIcon::from_name(&e.path, e.is_dir),
                            disk_path: None,
                        })
                        .collect()
                } else {
                    let mut dirs: BTreeMap<String, BrowserRow> = BTreeMap::new();
                    let mut files: Vec<BrowserRow> = Vec::new();
                    let prefix = if inner_dir.is_empty() {
                        String::new()
                    } else {
                        format!("{inner_dir}/")
                    };

                    for entry in &info.entries {
                        let Some(rel) = entry.path.strip_prefix(&prefix) else {
                            continue;
                        };
                        if rel.is_empty() {
                            continue;
                        }
                        if let Some((first, _)) = rel.split_once('/') {
                            let full_dir = format!("{prefix}{first}");
                            let dir_row = dirs.entry(full_dir.clone()).or_insert_with(|| BrowserRow {
                                id: full_dir,
                                name: first.to_string(),
                                is_parent: false,
                                is_dir: true,
                                is_archive: false,
                                size: 0,
                                packed_size: None,
                                type_label: "Folder".into(),
                                modified: entry.modified.clone(),
                                encrypted: entry.encrypted,
                                icon: FileIcon::Folder,
                                disk_path: None,
                            });
                            if !entry.is_dir {
                                dir_row.size += entry.size;
                                if let Some(p) = entry.packed_size {
                                    dir_row.packed_size =
                                        Some(dir_row.packed_size.unwrap_or(0) + p);
                                }
                            }
                            dir_row.encrypted |= entry.encrypted;
                        } else if entry.is_dir {
                            dirs.entry(entry.path.clone()).or_insert_with(|| BrowserRow {
                                id: entry.path.clone(),
                                name: rel.to_string(),
                                is_parent: false,
                                is_dir: true,
                                is_archive: false,
                                size: 0,
                                packed_size: None,
                                type_label: "Folder".into(),
                                modified: entry.modified.clone(),
                                encrypted: entry.encrypted,
                                icon: FileIcon::Folder,
                                disk_path: None,
                            });
                        } else {
                            files.push(BrowserRow {
                                id: entry.path.clone(),
                                name: rel.to_string(),
                                is_parent: false,
                                is_dir: false,
                                is_archive: false,
                                size: entry.size,
                                packed_size: entry.packed_size,
                                type_label: file_type_label(rel, false),
                                modified: entry.modified.clone(),
                                encrypted: entry.encrypted,
                                icon: FileIcon::from_name(rel, false),
                                disk_path: None,
                            });
                        }
                    }
                    let mut combined: Vec<BrowserRow> = dirs.into_values().collect();
                    combined.extend(files);
                    combined
                };
                self.sort_rows(&mut list);
                if query.is_empty() {
                    list.insert(
                        0,
                        BrowserRow {
                            id: "..".into(),
                            name: "..".into(),
                            is_parent: true,
                            is_dir: true,
                            is_archive: false,
                            size: 0,
                            packed_size: None,
                            type_label: if inner_dir.is_empty() {
                                "Exit archive".into()
                            } else {
                                "Parent folder".into()
                            },
                            modified: None,
                            encrypted: false,
                            icon: FileIcon::ParentDir,
                            disk_path: None,
                        },
                    );
                }
                list
            }
        };
        if rows.len() > 2500 {
            rows.truncate(2500);
        }
        rows
    }

    fn sort_rows(&self, rows: &mut [BrowserRow]) {
        rows.sort_by(|a, b| {
            match (a.is_dir, b.is_dir) {
                (true, false) => return std::cmp::Ordering::Less,
                (false, true) => return std::cmp::Ordering::Greater,
                _ => {}
            }
            let ord = match self.sort_col {
                SortColumn::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortColumn::Modified => a.modified.cmp(&b.modified),
                SortColumn::Type => a.type_label.cmp(&b.type_label),
                SortColumn::Size => a.size.cmp(&b.size),
            };
            if self.sort_asc {
                ord
            } else {
                ord.reverse()
            }
        });
    }

    fn toggle_sort(&mut self, col: SortColumn) {
        if self.sort_col == col {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_col = col;
            self.sort_asc = true;
        }
    }

    fn activate_row(&mut self, ctx: &egui::Context, row: &BrowserRow) {
        if row.is_parent {
            self.go_up();
            return;
        }
        match self.location.clone() {
            BrowserLocation::Local(dir) => {
                if let Some(p) = &row.disk_path {
                    if row.is_dir {
                        self.navigate_local(p.clone(), true);
                    } else if row.is_archive {
                        self.start_inspect(ctx, p.clone(), dir, None, false);
                    } else if let Err(e) = open_with_default_app(p) {
                        self.set_toast(ToastKind::Error, e);
                    }
                }
            }
            BrowserLocation::Archive { info, .. } => {
                if row.is_dir {
                    if let BrowserLocation::Archive { inner_dir, .. } = &mut self.location {
                        *inner_dir = row.id.clone();
                    }
                    self.search_filter.clear();
                    self.selected.clear();
                } else {
                    let pw = self.archive_password.clone();
                    self.start_view_entry(ctx, info.path, row.id.clone(), pw);
                }
            }
        }
    }

    fn render_menu_bar(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        let ctx = ui.ctx().clone();

        egui::Panel::top("openrar_menu_bar")
            .exact_size(32.0)
            .frame(
                Frame::new()
                    .fill(p.canvas)
                    .inner_margin(Margin::symmetric(14, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    if let Some(tex) = &self.logo_texture {
                        ui.image(egui::load::SizedTexture::new(tex.id(), Vec2::new(18.0, 18.0)));
                    }

                    ui.menu_button(RichText::new("File").size(12.5), |ui| {
                        if ui.button("Open archive…  (Ctrl+O)").clicked() {
                            ui.close();
                            self.open_archive_dialog(&ctx);
                        }
                        if ui.button("Open folder…").clicked() {
                            ui.close();
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.navigate_local(dir, true);
                            }
                        }
                        if ui.button("Refresh  (F5)").clicked() {
                            ui.close();
                            self.refresh_current(&ctx);
                        }
                        ui.separator();
                        if ui.button("Exit").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });

                    ui.menu_button(RichText::new("Commands").size(12.5), |ui| {
                        if ui.button("Add to archive…  (Ctrl+N)").clicked() {
                            ui.close();
                            self.trigger_add_action();
                        }
                        if ui.button("Extract to…  (Ctrl+E)").clicked() {
                            ui.close();
                            self.trigger_extract_action(&ctx);
                        }
                        if let Some(arch) = self.active_or_selected_archive() {
                            if ui.button("Extract Here").clicked() {
                                ui.close();
                                let dest = arch
                                    .parent()
                                    .map(Path::to_path_buf)
                                    .unwrap_or_else(|| self.current_local_dir());
                                let pw = self.archive_password.clone();
                                self.start_extract(&ctx, arch, dest, None, pw, true);
                            }
                        }
                        ui.separator();
                        if ui.button("Test archive").clicked() {
                            ui.close();
                            if let Some(arch) = self.active_or_selected_archive() {
                                let pw = self.archive_password.clone();
                                self.start_test(&ctx, arch, pw);
                            } else {
                                self.set_toast(ToastKind::Error, "Open or select an archive to test.");
                            }
                        }
                        if ui.button("View file").clicked() {
                            ui.close();
                            self.trigger_view_action(&ctx);
                        }
                        if ui.button("Delete  (Del)").clicked() {
                            ui.close();
                            self.trigger_delete_action();
                        }
                    });

                    ui.menu_button(RichText::new("Tools").size(12.5), |ui| {
                        if ui.button("Find files…  (Ctrl+F)").clicked() {
                            ui.close();
                            self.find_modal = Some(FindModal {
                                query: String::new(),
                                results: Vec::new(),
                                searched: false,
                            });
                        }
                        if ui.button("Wizard…").clicked() {
                            ui.close();
                            self.wizard_modal = Some(WizardModal {
                                mode_unpack: true,
                            });
                        }
                        if ui.button("Show Info").clicked() {
                            ui.close();
                            self.start_info(&ctx);
                        }
                        if ui.button("Repair ZIP archive").clicked() {
                            ui.close();
                            if let Some(arch) = self.active_or_selected_archive() {
                                self.start_repair(&ctx, arch);
                            } else {
                                self.set_toast(ToastKind::Error, "Open or select a ZIP archive to repair.");
                            }
                        }
                    });

                    ui.menu_button(RichText::new("Favorites").size(12.5), |ui| {
                        let cur = self.current_local_dir();
                        if ui.button("+ Add current folder").clicked() {
                            ui.close();
                            let name = cur
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| cur.display().to_string());
                            if !self.favorites.iter().any(|(_, p)| p == &cur) {
                                self.favorites.push((name, cur));
                            }
                        }
                        ui.separator();
                        let favs = self.favorites.clone();
                        for (label, path) in favs {
                            if ui.button(label).clicked() {
                                ui.close();
                                self.navigate_local(path, true);
                            }
                        }
                    });

                    ui.menu_button(RichText::new("Options").size(12.5), |ui| {
                        let mode_lbl = if self.dark_mode {
                            "Switch to Light Theme"
                        } else {
                            "Switch to Dark Theme"
                        };
                        if ui.button(mode_lbl).clicked() {
                            ui.close();
                            self.dark_mode = !self.dark_mode;
                            self.apply_theme(&ctx);
                        }
                        ui.separator();
                        if ui.button("Auto-Update Settings…").clicked() {
                            ui.close();
                            self.show_update_modal = true;
                        }
                        let shell_lbl = if cfg!(windows) { "Windows Context Menu…" } else { "Desktop Integration…" }; if ui.button(shell_lbl).clicked() {
                            ui.close();
                            self.shell_status = shell_integration_status();
                            self.show_shell_modal = true;
                        }
                    });

                    ui.menu_button(RichText::new("Help").size(12.5), |ui| {
                        if ui.button("Check for Updates…").clicked() {
                            ui.close();
                            self.show_update_modal = true;
                            self.start_update_check(&ctx, false);
                        }
                        ui.separator();
                        if ui.button("Shortcuts & About OpenRAR").clicked() {
                            ui.close();
                            self.show_about_modal = true;
                        }
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let theme_txt = if self.dark_mode { "Light" } else { "Dark" };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(theme_txt).size(11.5).color(p.muted),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            self.dark_mode = !self.dark_mode;
                            self.apply_theme(&ctx);
                        }
                    });
                });
            });
    }

    fn render_toolbar(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        let ctx = ui.ctx().clone();
        let busy = self.is_busy();
        let has_archive = self.active_or_selected_archive().is_some();

        egui::Panel::top("openrar_toolbar")
            .exact_size(68.0)
            .frame(
                Frame::new()
                    .fill(p.canvas)
                    .inner_margin(Margin::symmetric(16, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    if self.toolbar_button(ui, ToolbarIcon::Add, "Add", !busy) {
                        self.trigger_add_action();
                    }
                    if self.toolbar_button(ui, ToolbarIcon::Extract, "Extract", !busy) {
                        self.trigger_extract_action(&ctx);
                    }
                    if self.toolbar_button(ui, ToolbarIcon::Test, "Test", !busy && has_archive) {
                        if let Some(arch) = self.active_or_selected_archive() {
                            let pw = self.archive_password.clone();
                            self.start_test(&ctx, arch, pw);
                        }
                    }

                    self.toolbar_divider(ui, p.divider);

                    if self.toolbar_button(ui, ToolbarIcon::Find, "Find", !busy) {
                        self.find_modal = Some(FindModal {
                            query: String::new(),
                            results: Vec::new(),
                            searched: false,
                        });
                    }
                    if self.toolbar_button(ui, ToolbarIcon::Wizard, "Wizard", !busy) {
                        self.wizard_modal = Some(WizardModal {
                            mode_unpack: true,
                        });
                    }
                    if self.toolbar_button(ui, ToolbarIcon::View, "View", !busy) {
                        self.trigger_view_action(&ctx);
                    }
                    if self.toolbar_button(ui, ToolbarIcon::Info, "Info", !busy) {
                        self.start_info(&ctx);
                    }

                    self.toolbar_divider(ui, p.divider);

                    if self.toolbar_button(
                        ui,
                        ToolbarIcon::Delete,
                        "Delete",
                        !busy && !self.selected.is_empty(),
                    ) {
                        self.trigger_delete_action();
                    }
                    if self.toolbar_button(ui, ToolbarIcon::Repair, "Repair", !busy && has_archive) {
                        if let Some(arch) = self.active_or_selected_archive() {
                            self.start_repair(&ctx, arch);
                        }
                    }
                });
            });
    }

    fn toolbar_divider(&self, ui: &mut egui::Ui, color: Color32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(10.0, 38.0), Sense::hover());
        ui.painter().line_segment(
            [
                Pos2::new(rect.center().x, rect.top() + 4.0),
                Pos2::new(rect.center().x, rect.bottom() - 4.0),
            ],
            Stroke::new(1.0, color),
        );
    }

    fn toolbar_button(
        &self,
        ui: &mut egui::Ui,
        icon: ToolbarIcon,
        label: &str,
        enabled: bool,
    ) -> bool {
        let p = self.palette();
        let size = Vec2::new(66.0, 56.0);
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(size, sense);

        if enabled && response.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(10), p.surface);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0, p.border),
                StrokeKind::Inside,
            );
        }

        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.top() + 20.0),
            Vec2::new(24.0, 24.0),
        );
        paint_toolbar_icon(ui.painter(), icon_rect, icon, enabled);

        let text_color = if enabled {
            p.text
        } else {
            Color32::from_rgba_unmultiplied(p.muted.r(), p.muted.g(), p.muted.b(), 120)
        };
        ui.painter().text(
            Pos2::new(rect.center().x, rect.bottom() - 12.0),
            egui::Align2::CENTER_CENTER,
            label,
            FontId::proportional(11.5),
            text_color,
        );

        enabled && response.clicked()
    }

    fn render_address_bar(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        let can_back =
            !self.back_stack.is_empty() || matches!(self.location, BrowserLocation::Archive { .. });
        let can_fwd = !self.forward_stack.is_empty();

        Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // Back / Forward / Up vector icon buttons
                    if vector_icon_button(ui, UiIcon::Back, Vec2::splat(24.0), can_back, false, p)
                        .on_hover_text("Back")
                        .clicked()
                    {
                        self.go_back();
                    }
                    if vector_icon_button(ui, UiIcon::Forward, Vec2::splat(24.0), can_fwd, false, p)
                        .on_hover_text("Forward")
                        .clicked()
                    {
                        self.go_forward();
                    }
                    if vector_icon_button(ui, UiIcon::Up, Vec2::splat(24.0), true, false, p)
                        .on_hover_text("Up one level (Backspace)")
                        .clicked()
                    {
                        self.go_up();
                    }

                    ui.separator();

                    // Breadcrumb path OR editable text input
                    if self.editing_address {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.address_input)
                                .desired_width((ui.available_width() - 250.0).max(160.0)),
                        );
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            let target = PathBuf::from(self.address_input.trim());
                            self.editing_address = false;
                            if target.is_dir() {
                                self.navigate_local(target, true);
                            } else if target.is_file() && ArchiveFormat::detect(&target).is_some() {
                                let parent = target
                                    .parent()
                                    .map(Path::to_path_buf)
                                    .unwrap_or_else(|| self.current_local_dir());
                                let ctx = ui.ctx().clone();
                                self.start_inspect(&ctx, target, parent, None, false);
                            } else {
                                self.set_toast(
                                    ToastKind::Error,
                                    format!("Path not found: {}", target.display()),
                                );
                            }
                        }
                    } else {
                        self.render_breadcrumbs(ui);
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // List / Grid view toggle (vector icons on right of Fluent bar)
                        let list_active = self.view_mode == ViewMode::List;
                        if vector_icon_button(ui, UiIcon::ViewList, Vec2::splat(26.0), true, list_active, p)
                            .on_hover_text("List view")
                            .clicked()
                        {
                            self.view_mode = ViewMode::List;
                        }
                        let grid_active = self.view_mode == ViewMode::Grid;
                        if vector_icon_button(ui, UiIcon::ViewGrid, Vec2::splat(26.0), true, grid_active, p)
                            .on_hover_text("Grid view")
                            .clicked()
                        {
                            self.view_mode = ViewMode::Grid;
                        }

                        ui.separator();

                        // Quick Drives & Favorites dropdown
                        let menu_resp = vector_icon_button(
                            ui,
                            UiIcon::ChevronDown,
                            Vec2::splat(26.0),
                            true,
                            false,
                            p,
                        )
                        .on_hover_text("Drives & Favorites");
                        egui::Popup::menu(&menu_resp).show(|ui| {
                            ui.label(RichText::new("Drives").size(11.0).color(p.muted));
                            for drv in list_drives() {
                                if ui.button(drv.display().to_string()).clicked() {
                                    ui.close();
                                    self.navigate_local(drv, true);
                                }
                            }
                            ui.separator();
                            ui.label(RichText::new("Favorites").size(11.0).color(p.muted));
                            let favs = self.favorites.clone();
                            for (name, path) in favs {
                                if ui.button(name).clicked() {
                                    ui.close();
                                    self.navigate_local(path, true);
                                }
                            }
                        });

                        // Quick filter box
                        ui.add(
                            egui::TextEdit::singleline(&mut self.search_filter)
                                .hint_text("Filter…")
                                .desired_width(120.0),
                        );
                    });
                });
            });
    }

    fn render_breadcrumbs(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        match self.location.clone() {
            BrowserLocation::Local(dir) => {
                let is_unix_root = !cfg!(windows) && dir.is_absolute();
                let mut accum = if is_unix_root {
                    PathBuf::from("/")
                } else {
                    PathBuf::new()
                };
                let comps: Vec<String> = dir
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .filter(|s| s != "\\" && s != "/")
                    .collect();
                if is_unix_root {
                    let root_is_last = comps.is_empty();
                    let mut rt = RichText::new("/").size(12.5).color(if root_is_last {
                        p.text
                    } else {
                        p.muted
                    });
                    if root_is_last {
                        rt = rt.strong();
                    }
                    if ui.add(egui::Button::new(rt).frame(false)).clicked() && !root_is_last {
                        self.navigate_local(PathBuf::from("/"), true);
                    }
                }
                for (i, part) in comps.iter().enumerate() {
                    if i == 0 && part.ends_with(':') {
                        accum.push(format!("{part}\\"));
                    } else {
                        accum.push(part);
                    }
                    if i > 0 || is_unix_root {
                        paint_inline_icon(ui, UiIcon::ChevronRight, 11.0, p.muted);
                    }
                    let is_last = i + 1 == comps.len();
                    let target = accum.clone();
                    let mut rt = RichText::new(part).size(12.5).color(if is_last {
                        p.text
                    } else {
                        p.muted
                    });
                    if is_last {
                        rt = rt.strong();
                    }
                    if ui.add(egui::Button::new(rt).frame(false)).clicked() && !is_last {
                        self.navigate_local(target, true);
                    }
                }
                if vector_icon_button(ui, UiIcon::Edit, Vec2::splat(22.0), true, false, p)
                    .on_hover_text("Edit path (Ctrl+L)")
                    .clicked()
                {
                    self.editing_address = true;
                    self.address_input = dir.display().to_string();
                }
            }
            BrowserLocation::Archive {
                parent_dir,
                info,
                inner_dir,
            } => {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(
                                parent_dir
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| parent_dir.display().to_string()),
                            )
                            .size(12.5)
                            .color(p.muted),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    self.navigate_local(parent_dir, false);
                }
                paint_inline_icon(ui, UiIcon::ChevronRight, 11.0, p.muted);
                let arch_name = info
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let badge = Frame::new()
                    .fill(p.selected)
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(5, 1));
                badge.show(ui, |ui| {
                    ui.label(
                        RichText::new(info.format.label())
                            .font(FontId::monospace(10.0))
                            .strong()
                            .color(p.accent),
                    );
                });
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(arch_name)
                                .size(12.5)
                                .strong()
                                .color(if inner_dir.is_empty() { p.text } else { p.accent }),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    if let BrowserLocation::Archive { inner_dir: d, .. } = &mut self.location {
                        d.clear();
                    }
                }
                if !inner_dir.is_empty() {
                    let parts: Vec<String> = inner_dir.split('/').map(String::from).collect();
                    let mut accum = String::new();
                    for (i, part) in parts.iter().enumerate() {
                        if i > 0 {
                            accum.push('/');
                        }
                        accum.push_str(part);
                        paint_inline_icon(ui, UiIcon::ChevronRight, 11.0, p.muted);
                        let target = accum.clone();
                        let is_last = i + 1 == parts.len();
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(part)
                                        .size(12.5)
                                        .color(if is_last { p.text } else { p.muted }),
                                )
                                .frame(false),
                            )
                            .clicked()
                            && !is_last
                        {
                            if let BrowserLocation::Archive { inner_dir: d, .. } = &mut self.location {
                                *d = target;
                            }
                        }
                    }
                }
            }
        }
    }

    fn render_file_view(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        let rows = self.visible_rows();
        let ctx = ui.ctx().clone();
        let in_archive = matches!(self.location, BrowserLocation::Archive { .. });

        Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(0, 4))
            .show(ui, |ui| {
                if self.view_mode == ViewMode::Grid {
                    self.render_grid_view(ui, &ctx, &rows);
                    return;
                }

                let total_w = ui.available_width();
                let col_size = 96.0;
                let col_packed = if in_archive { 88.0 } else { 0.0 };
                let col_type = 156.0;
                let col_mod = 152.0;
                let col_name =
                    (total_w - col_size - col_packed - col_type - col_mod - 34.0).max(180.0);

                // Table header
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    self.sort_header(ui, "Name", SortColumn::Name, col_name);
                    self.sort_header(ui, "Date Modified", SortColumn::Modified, col_mod);
                    self.sort_header(ui, "Type", SortColumn::Type, col_type);
                    self.sort_header(ui, "Size", SortColumn::Size, col_size);
                    if in_archive {
                        ui.allocate_ui(Vec2::new(col_packed, 24.0), |ui| {
                            ui.label(RichText::new("Packed").size(11.5).color(p.muted));
                        });
                    }
                });

                ui.separator();

                if rows.is_empty() {
                    ui.add_space(48.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Empty folder").size(13.0).color(p.muted));
                    });
                    ui.add_space(48.0);
                    return;
                }

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (idx, row) in rows.iter().enumerate() {
                            let is_sel = !row.is_parent && self.selected.contains(&row.id);
                            let row_h = 34.0;
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), row_h),
                                Sense::click(),
                            );

                            let bg = if is_sel {
                                p.selected
                            } else if response.hovered() {
                                p.hover
                            } else if idx % 2 == 1 {
                                p.zebra
                            } else {
                                p.surface
                            };
                            ui.painter().rect_filled(rect, 0.0, bg);

                            let mut row_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(rect)
                                    .layout(Layout::left_to_right(Align::Center)),
                            );
                            row_ui.add_space(14.0);

                            // Name cell with multi-color icon
                            row_ui.allocate_ui_with_layout(
                                Vec2::new(col_name, row_h),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    let (icon_rect, _) =
                                        ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::hover());
                                    paint_file_icon(ui.painter(), icon_rect, row.icon);
                                    ui.add_space(4.0);
                                    let lock = if row.encrypted { " [locked]" } else { "" };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("{}{lock}", row.name))
                                                .size(13.0)
                                                .color(p.text),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                },
                            );

                            // Modified
                            row_ui.allocate_ui_with_layout(
                                Vec2::new(col_mod, row_h),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    let m = row.modified.as_deref().unwrap_or("--");
                                    ui.label(RichText::new(m).size(12.0).color(p.muted));
                                },
                            );

                            // Type
                            row_ui.allocate_ui_with_layout(
                                Vec2::new(col_type, row_h),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&row.type_label)
                                                .size(12.0)
                                                .color(p.muted),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                },
                            );

                            // Size
                            row_ui.allocate_ui_with_layout(
                                Vec2::new(col_size, row_h),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    let s = if row.is_dir && row.size == 0 {
                                        "--".to_string()
                                    } else {
                                        format_bytes(row.size)
                                    };
                                    ui.label(RichText::new(s).size(12.0).color(p.muted));
                                },
                            );

                            if in_archive {
                                row_ui.allocate_ui_with_layout(
                                    Vec2::new(col_packed, row_h),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        let s = row
                                            .packed_size
                                            .map(format_bytes)
                                            .unwrap_or_else(|| "--".into());
                                        ui.label(RichText::new(s).size(12.0).color(p.muted));
                                    },
                                );
                            }

                            if response.double_clicked() {
                                self.activate_row(&ctx, row);
                            } else if response.clicked() && !row.is_parent {
                                let ctrl = ctx.input(|i| i.modifiers.command);
                                if ctrl {
                                    if is_sel {
                                        self.selected.remove(&row.id);
                                    } else {
                                        self.selected.insert(row.id.clone());
                                    }
                                } else {
                                    self.selected.clear();
                                    self.selected.insert(row.id.clone());
                                }
                            }

                            // Right-click row context menu
                            if !row.is_parent {
                                response.context_menu(|ui| {
                                    if !self.selected.contains(&row.id) {
                                        self.selected.clear();
                                        self.selected.insert(row.id.clone());
                                    }
                                    if ui.button("Open / View").clicked() {
                                        ui.close();
                                        self.activate_row(&ctx, row);
                                    }
                                    if row.is_archive || in_archive {
                                        if ui.button("Extract To…").clicked() {
                                            ui.close();
                                            self.trigger_extract_action(&ctx);
                                        }
                                        if let Some(arch) = self.active_or_selected_archive() {
                                            if ui.button("Extract Here").clicked() {
                                                ui.close();
                                                let dest = arch
                                                    .parent()
                                                    .map(Path::to_path_buf)
                                                    .unwrap_or_else(|| self.current_local_dir());
                                                let pw = self.archive_password.clone();
                                                self.start_extract(&ctx, arch, dest, None, pw, true);
                                            }
                                        }
                                    }
                                    if !in_archive {
                                        ui.separator();
                                        if ui.button("Add to archive…").clicked() {
                                            ui.close();
                                            self.trigger_add_action();
                                        }
                                        if let Some(dp) = row.disk_path.clone() {
                                            let stem = dp
                                                .file_stem()
                                                .map(|s| s.to_string_lossy().to_string())
                                                .unwrap_or_else(|| "archive".into());
                                            if ui.button(format!("Add to \"{stem}.zip\"")).clicked() {
                                                ui.close();
                                                let out = dp
                                                    .parent()
                                                    .unwrap_or_else(|| Path::new("."))
                                                    .join(format!("{stem}.zip"));
                                                self.start_create(
                                                    &ctx,
                                                    vec![dp],
                                                    out,
                                                    CreateFormat::Zip,
                                                    CompressionLevel::Normal,
                                                );
                                            }
                                        }
                                    }
                                    ui.separator();
                                    if ui.button("Info").clicked() {
                                        ui.close();
                                        self.start_info(&ctx);
                                    }
                                    if ui.button("Delete").clicked() {
                                        ui.close();
                                        self.trigger_delete_action();
                                    }
                                });
                            }
                        }
                    });
            });
    }

    fn render_grid_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rows: &[BrowserRow]) {
        let p = self.palette();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.0);
                let tile_w = 112.0;
                let tile_h = 92.0;
                let cols = ((ui.available_width() - 24.0) / (tile_w + 10.0))
                    .floor()
                    .max(2.0) as usize;

                for chunk in rows.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        for row in chunk {
                            let is_sel = !row.is_parent && self.selected.contains(&row.id);
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click());
                            if is_sel {
                                ui.painter()
                                    .rect_filled(rect, CornerRadius::same(8), p.selected);
                            } else if resp.hovered() {
                                ui.painter()
                                    .rect_filled(rect, CornerRadius::same(8), p.hover);
                            }

                            let icon_rect = Rect::from_center_size(
                                Pos2::new(rect.center().x, rect.top() + 34.0),
                                Vec2::new(36.0, 36.0),
                            );
                            paint_file_icon(ui.painter(), icon_rect, row.icon);

                            let short = if row.name.chars().count() > 15 {
                                let s: String = row.name.chars().take(13).collect();
                                format!("{s}…")
                            } else {
                                row.name.clone()
                            };
                            ui.painter().text(
                                Pos2::new(rect.center().x, rect.bottom() - 18.0),
                                egui::Align2::CENTER_CENTER,
                                short,
                                FontId::proportional(11.5),
                                p.text,
                            );

                            if resp.double_clicked() {
                                self.activate_row(ctx, row);
                            } else if resp.clicked() && !row.is_parent {
                                let ctrl = ctx.input(|i| i.modifiers.command);
                                if ctrl {
                                    if is_sel {
                                        self.selected.remove(&row.id);
                                    } else {
                                        self.selected.insert(row.id.clone());
                                    }
                                } else {
                                    self.selected.clear();
                                    self.selected.insert(row.id.clone());
                                }
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
            });
    }

    fn sort_header(&mut self, ui: &mut egui::Ui, label: &str, col: SortColumn, width: f32) {
        let p = self.palette();
        let is_active = self.sort_col == col;
        ui.allocate_ui_with_layout(
            Vec2::new(width, 24.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let col_color = if is_active { p.text } else { p.muted };
                let clicked = ui
                    .add(
                        egui::Button::new(RichText::new(label).size(11.5).color(col_color))
                            .frame(false),
                    )
                    .clicked();
                let mut arrow_clicked = false;
                if is_active {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::click());
                    paint_ui_icon(
                        ui.painter(),
                        r,
                        if self.sort_asc {
                            UiIcon::SortAsc
                        } else {
                            UiIcon::SortDesc
                        },
                        col_color,
                    );
                    arrow_clicked = resp.clicked();
                }
                if clicked || arrow_clicked {
                    self.toggle_sort(col);
                }
            },
        );
    }

    fn render_status_bar(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        egui::Panel::bottom("openrar_status_bar")
            .exact_size(30.0)
            .frame(
                Frame::new()
                    .fill(p.canvas)
                    .inner_margin(Margin::symmetric(16, 5))
                    .stroke(Stroke::new(1.0, p.border)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(task) = &mut self.active_task {
                        ui.spinner();
                        let pct = task
                            .progress
                            .as_ref()
                            .map(|pr| {
                                if pr.total > 0 {
                                    ((pr.done as f32 / pr.total as f32) * 100.0).min(100.0) as u32
                                } else {
                                    0
                                }
                            })
                            .unwrap_or(0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("{} ({pct}%) — Click to show", task.title))
                                        .size(12.0)
                                        .color(p.accent),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            task.minimized = false;
                        }
                    } else {
                        match &self.location {
                            BrowserLocation::Local(_) => {
                                let folders = self.local_rows.iter().filter(|r| r.is_dir).count();
                                let files = self.local_rows.iter().filter(|r| !r.is_dir).count();
                                let total_sz: u64 = self.local_rows.iter().map(|r| r.size).sum();
                                ui.label(
                                    RichText::new(format!(
                                        "Total {folders} folders and {files} files ({})",
                                        format_bytes(total_sz)
                                    ))
                                    .size(11.5)
                                    .color(p.muted),
                                );
                            }
                            BrowserLocation::Archive { info, .. } => {
                                let unpacked = info.total_unpacked();
                                ui.label(
                                    RichText::new(format!(
                                        "{} files, {} folders  ·  {} -> {} ({} saved)",
                                        info.file_count(),
                                        info.folder_count(),
                                        format_bytes(unpacked),
                                        format_bytes(info.file_size),
                                        format_savings(unpacked, Some(info.file_size))
                                    ))
                                    .size(11.5)
                                    .color(p.muted),
                                );
                            }
                        }
                        if !self.selected.is_empty() {
                            ui.label(
                                RichText::new(format!("  ·  {} selected", self.selected.len()))
                                    .size(11.5)
                                    .color(p.accent),
                            );
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("RAR · ZIP · 7Z · TAR · TAR.GZ · GZ")
                                .size(11.0)
                                .color(p.muted),
                        );
                    });
                });
            });
    }

    fn render_toast(&mut self, ui: &mut egui::Ui) {
        let Some(toast) = self.toast.clone() else {
            return;
        };
        let p = self.palette();
        let dot = match toast.kind {
            ToastKind::Success => p.success,
            ToastKind::Error => p.danger,
        };
        Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, dot))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    paint_inline_icon(ui, UiIcon::StatusDot, 12.0, dot);
                    ui.label(RichText::new(&toast.text).size(12.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("×").color(p.muted)).frame(false))
                            .clicked()
                        {
                            self.toast = None;
                        }
                    });
                });
            });
        ui.add_space(6.0);
    }

    /// Floating Fluent progress popup matching the bottom-right card in the reference design.
    fn render_progress_popup(&mut self, ctx: &egui::Context) {
        let p = self.palette();
        let Some(task) = &mut self.active_task else {
            return;
        };
        if task.minimized {
            return;
        }
        let elapsed_secs = task.started_at.elapsed().as_secs();
        let (frac, pct, current_name) = match &task.progress {
            Some(pr) if pr.total > 0 => {
                let f = (pr.done as f32 / pr.total as f32).clamp(0.0, 1.0);
                (f, (f * 100.0).round() as u32, pr.current.clone())
            }
            _ => (0.0, 0, task.name.clone()),
        };
        let eta_secs = if frac > 0.03 {
            (((elapsed_secs as f32) / frac) - (elapsed_secs as f32)).max(0.0) as u64
        } else {
            0
        };
        let fmt_hms = |secs: u64| format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60);

        let paused = task.control.is_paused();
        let title = if paused {
            format!("{} (Paused)", task.title)
        } else {
            task.title.clone()
        };

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-20.0, -44.0))
            .fixed_size(Vec2::new(380.0, 0.0))
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Destination: {}", task.destination))
                        .size(12.0)
                        .color(p.text),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Name: {current_name}"))
                            .size(12.0)
                            .color(p.muted),
                    )
                    .truncate(),
                );
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(fmt_hms(elapsed_secs))
                            .font(FontId::monospace(11.5))
                            .color(p.muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(fmt_hms(eta_secs))
                                .font(FontId::monospace(11.5))
                                .color(p.muted),
                        );
                    });
                });

                // Smooth Fluent cobalt progress bar
                let (bar_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 14.0), Sense::hover());
                ui.painter()
                    .rect_filled(bar_rect, CornerRadius::same(7), p.progress_track);
                let fill_w = (bar_rect.width() * frac).max(if frac > 0.0 { 12.0 } else { 0.0 });
                let fill_rect =
                    Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
                ui.painter()
                    .rect_filled(fill_rect, CornerRadius::same(7), p.accent);

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Processed").size(12.0).color(p.muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("{pct}%")).size(12.0).strong().color(p.text));
                    });
                });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add_space(34.0);
                    if progress_pill_button(ui, UiIcon::ChevronDown, "Minimize", p.accent, p) {
                        task.minimized = true;
                    }
                    ui.add_space(28.0);
                    let pause_lbl = if paused { "Resume" } else { "Pause" };
                    let pause_ico = if paused { UiIcon::Play } else { UiIcon::Pause };
                    if progress_pill_button(ui, pause_ico, pause_lbl, p.accent, p) {
                        task.control.toggle_pause();
                    }
                    ui.add_space(28.0);
                    if progress_pill_button(ui, UiIcon::Close, "Cancel", p.danger, p) {
                        task.control.cancel();
                    }
                });
                ui.add_space(4.0);
            });
    }

    fn render_modals(&mut self, ctx: &egui::Context) {
        self.render_extract_modal(ctx);
        self.render_create_modal(ctx);
        self.render_password_modal(ctx);
        self.render_viewer_modal(ctx);
        self.render_find_modal(ctx);
        self.render_info_modal(ctx);
        self.render_delete_modal(ctx);
        self.render_wizard_modal(ctx);
        self.render_shell_modal(ctx);
        self.render_update_modal(ctx);
        self.render_about_modal(ctx);
        self.render_progress_popup(ctx);
    }

    fn render_extract_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.extract_modal.clone() else {
            return;
        };
        let p = self.palette();
        let mut close = false;
        let mut run = false;
        let arch_stem = modal
            .archive_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "extracted".into());

        egui::Window::new("Extract To")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(450.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Archive: {}",
                        modal
                            .archive_path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    ))
                    .size(12.0)
                    .color(p.muted),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("Destination folder").size(12.0).color(p.muted));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut modal.dest).desired_width(340.0));
                    if ui.button("Browse…").clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            modal.dest = folder.display().to_string();
                        }
                    }
                });
                ui.add_space(8.0);
                ui.checkbox(
                    &mut modal.create_subfolder,
                    format!("Create subfolder \"{arch_stem}\""),
                );
                ui.checkbox(&mut modal.overwrite, "Overwrite existing files");
                if self.current_archive_info().is_some() && !self.selected.is_empty() {
                    ui.checkbox(
                        &mut modal.only_selected,
                        format!("Only extract selected ({})", self.selected.len()),
                    );
                }
                ui.checkbox(&mut modal.show_password, "Password-protected archive");
                if modal.show_password {
                    ui.add(
                        egui::TextEdit::singleline(&mut modal.password)
                            .password(true)
                            .hint_text("Enter password")
                            .desired_width(f32::INFINITY),
                    );
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ok = egui::Button::new(
                            RichText::new("Extract").color(p.accent_text).strong(),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE);
                        if ui.add_enabled(!modal.dest.trim().is_empty(), ok).clicked() {
                            run = true;
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            });

        if run {
            let mut dest = PathBuf::from(modal.dest.trim());
            if modal.create_subfolder {
                dest = dest.join(&arch_stem);
            }
            let selected = if modal.only_selected && !self.selected.is_empty() {
                Some(self.selected.clone())
            } else {
                None
            };
            let pw = if modal.show_password && !modal.password.is_empty() {
                Some(modal.password.clone())
            } else {
                self.archive_password.clone()
            };
            self.start_extract(ctx, modal.archive_path.clone(), dest, selected, pw, modal.overwrite);
        }

        if close {
            self.extract_modal = None;
        } else {
            self.extract_modal = Some(modal);
        }
    }

    fn render_create_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.create_modal.clone() else {
            return;
        };
        let p = self.palette();
        let mut close = false;
        let mut run = false;

        egui::Window::new("Add to Archive")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(480.0, 0.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Items ({})", modal.sources.len()))
                            .size(12.0)
                            .color(p.muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("+ Folder").clicked() {
                            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                                if !modal.sources.contains(&d) {
                                    modal.sources.push(d);
                                }
                            }
                        }
                        if ui.button("+ Files").clicked() {
                            if let Some(files) = rfd::FileDialog::new().pick_files() {
                                for f in files {
                                    if !modal.sources.contains(&f) {
                                        modal.sources.push(f);
                                    }
                                }
                            }
                        }
                    });
                });

                Frame::new()
                    .fill(p.zebra)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_min_height(88.0);
                        ui.set_max_height(136.0);
                        if modal.sources.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(28.0);
                                ui.label(
                                    RichText::new("Add files or folders, or drop them onto the window")
                                        .size(12.0)
                                        .color(p.muted),
                                );
                            });
                        } else {
                            let mut rm = None;
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                for (idx, src) in modal.sources.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        let name = src
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or_else(|| src.display().to_string());
                                        ui.label(RichText::new(name).size(12.5).color(p.text));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("×").color(p.muted),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                rm = Some(idx);
                                            }
                                        });
                                    });
                                }
                            });
                            if let Some(idx) = rm {
                                modal.sources.remove(idx);
                            }
                        }
                    });

                ui.add_space(8.0);
                ui.label(RichText::new("Archive format").size(12.0).color(p.muted));
                ui.horizontal(|ui| {
                    for &fmt in CreateFormat::ALL {
                        let active = modal.format == fmt;
                        let btn = egui::Button::new(
                            RichText::new(fmt.label()).color(if active {
                                p.accent_text
                            } else {
                                p.text
                            }),
                        )
                        .fill(if active { p.accent } else { p.zebra });
                        if ui.add(btn).clicked() && modal.format != fmt {
                            modal.format = fmt;
                            modal.output_path =
                                replace_archive_extension(&modal.output_path, fmt.extension());
                        }
                    }
                });

                if matches!(modal.format, CreateFormat::Zip | CreateFormat::TarGz) {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Compression").size(12.0).color(p.muted));
                    ui.horizontal(|ui| {
                        for &lvl in CompressionLevel::ALL {
                            let active = modal.level == lvl;
                            let btn = egui::Button::new(
                                RichText::new(lvl.label()).color(if active {
                                    p.accent_text
                                } else {
                                    p.text
                                }),
                            )
                            .fill(if active { p.accent } else { p.zebra });
                            if ui.add(btn).clicked() {
                                modal.level = lvl;
                            }
                        }
                    });
                }

                ui.add_space(8.0);
                ui.label(RichText::new("Output path").size(12.0).color(p.muted));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut modal.output_path).desired_width(365.0));
                    if ui.button("Save As…").clicked() {
                        if let Some(save) = rfd::FileDialog::new()
                            .set_file_name(format!("archive.{}", modal.format.extension()))
                            .save_file()
                        {
                            if let Some(d) = CreateFormat::from_output_path(&save) {
                                modal.format = d;
                            }
                            modal.output_path = save.display().to_string();
                        }
                    }
                });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let can = !modal.sources.is_empty() && !modal.output_path.trim().is_empty();
                        let ok = egui::Button::new(
                            RichText::new("Create Archive").color(p.accent_text).strong(),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE);
                        if ui.add_enabled(can, ok).clicked() {
                            run = true;
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            });

        if run {
            self.start_create(
                ctx,
                modal.sources.clone(),
                PathBuf::from(modal.output_path.trim()),
                modal.format,
                modal.level,
            );
        }
        if close {
            self.create_modal = None;
        } else {
            self.create_modal = Some(modal);
        }
    }

    fn render_password_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.password_modal.clone() else {
            return;
        };
        let p = self.palette();
        let mut close = false;
        let mut submit = false;

        egui::Window::new("Password Required")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(360.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Enter the password for this encrypted archive.")
                        .size(12.5)
                        .color(p.muted),
                );
                ui.add_space(6.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut modal.password)
                        .password(true)
                        .hint_text("Password")
                        .desired_width(f32::INFINITY),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit = true;
                    close = true;
                }
                if let Some(err) = &modal.error {
                    ui.label(RichText::new(err).size(12.0).color(p.danger));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ok = egui::Button::new(
                            RichText::new("Unlock").color(p.accent_text).strong(),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE);
                        if ui.add_enabled(!modal.password.is_empty(), ok).clicked() {
                            submit = true;
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            });

        if submit {
            let pw = Some(modal.password.clone());
            self.archive_password = pw.clone();
            match modal.action.clone() {
                PendingPasswordAction::Inspect {
                    path,
                    parent_dir,
                    auto_extract_dialog,
                } => self.start_inspect(ctx, path, parent_dir, pw, auto_extract_dialog),
                PendingPasswordAction::Extract {
                    archive,
                    dest,
                    selected,
                    overwrite,
                } => self.start_extract(ctx, archive, dest, selected, pw, overwrite),
                PendingPasswordAction::Test(path) => self.start_test(ctx, path, pw),
                PendingPasswordAction::View {
                    archive,
                    entry_path,
                } => self.start_view_entry(ctx, archive, entry_path, pw),
            }
        }
        if close {
            self.password_modal = None;
        } else {
            self.password_modal = Some(modal);
        }
    }

    fn render_viewer_modal(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.viewer_modal.clone() else {
            return;
        };
        let p = self.palette();
        let mut close = false;

        egui::Window::new(format!("View — {}", modal.title))
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_size(Vec2::new(620.0, 420.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let note = if modal.truncated {
                        format!("Showing first {} (truncated)", format_bytes(modal.byte_len as u64))
                    } else {
                        format_bytes(modal.byte_len as u64)
                    };
                    ui.label(RichText::new(note).size(11.5).color(p.muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                        if modal.entry_path.is_none() && ui.button("Open Externally").clicked() {
                            let _ = open_with_default_app(&modal.source_path);
                        }
                        if let Some(txt) = &modal.text {
                            if ui.button("Copy Text").clicked() {
                                ui.ctx().copy_text(txt.clone());
                            }
                        }
                    });
                });
                ui.separator();

                if let Some(txt) = &modal.text {
                    egui::ScrollArea::both()
                        .max_height(340.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(txt).font(FontId::monospace(12.0)).color(p.text),
                                )
                                .selectable(true),
                            );
                        });
                } else {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Binary file preview is not plain text.")
                                .size(13.0)
                                .color(p.muted),
                        );
                        ui.label(
                            RichText::new("Extract it or open with your default Windows application.")
                                .size(12.0)
                                .color(p.muted),
                        );
                    });
                    ui.add_space(40.0);
                }
            });

        if close {
            self.viewer_modal = None;
        }
    }

    fn render_find_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.find_modal.clone() else {
            return;
        };
        let p = self.palette();
        let mut close = false;
        let mut jump_to: Option<FindResult> = None;

        egui::Window::new("Find Files")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(500.0, 0.0))
            .show(ctx, |ui| {
                let mut run_search = false;
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut modal.query)
                            .hint_text("Filename contains… (e.g. .pdf, readme)")
                            .desired_width(380.0),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        run_search = true;
                    }
                    let btn = egui::Button::new(RichText::new("Search").color(p.accent_text))
                        .fill(p.accent)
                        .stroke(Stroke::NONE);
                    if ui.add(btn).clicked() {
                        run_search = true;
                    }
                });

                if run_search {
                    let q = modal.query.trim().to_lowercase();
                    modal.results.clear();
                    modal.searched = true;
                    if !q.is_empty() {
                        match &self.location {
                            BrowserLocation::Archive { info, .. } => {
                                for e in &info.entries {
                                    if e.path.to_lowercase().contains(&q) {
                                        modal.results.push(FindResult {
                                            display: e.path.clone(),
                                            is_dir: e.is_dir,
                                            size: e.size,
                                            disk_path: None,
                                            archive_entry: Some(e.path.clone()),
                                        });
                                        if modal.results.len() >= 200 {
                                            break;
                                        }
                                    }
                                }
                            }
                            BrowserLocation::Local(dir) => {
                                for entry in WalkDir::new(dir).max_depth(6).into_iter().flatten() {
                                    let name = entry.file_name().to_string_lossy().to_lowercase();
                                    if name.contains(&q) {
                                        let p = entry.path().to_path_buf();
                                        let rel = p
                                            .strip_prefix(dir)
                                            .unwrap_or(&p)
                                            .display()
                                            .to_string();
                                        let is_dir = entry.file_type().is_dir();
                                        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                                        modal.results.push(FindResult {
                                            display: rel,
                                            is_dir,
                                            size,
                                            disk_path: Some(p),
                                            archive_entry: None,
                                        });
                                        if modal.results.len() >= 200 {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                ui.add_space(8.0);
                if modal.searched {
                    ui.label(
                        RichText::new(format!("{} matches", modal.results.len()))
                            .size(11.5)
                            .color(p.muted),
                    );
                    Frame::new()
                        .fill(p.zebra)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_min_height(150.0);
                            ui.set_max_height(240.0);
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                for r in &modal.results {
                                    ui.horizontal(|ui| {
                                        if r.is_dir {
                                            paint_inline_icon(ui, UiIcon::ChevronRight, 11.0, p.muted);
                                        }
                                        let lbl = if r.is_dir {
                                            r.display.clone()
                                        } else {
                                            format!("{}  ({})", r.display, format_bytes(r.size))
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(RichText::new(lbl).size(12.0))
                                                    .frame(false),
                                            )
                                            .clicked()
                                        {
                                            jump_to = Some(r.clone());
                                            close = true;
                                        }
                                    });
                                }
                            });
                        });
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
            });

        if let Some(hit) = jump_to {
            if let Some(dp) = hit.disk_path {
                if dp.is_dir() {
                    self.navigate_local(dp, true);
                } else if ArchiveFormat::detect(&dp).is_some() {
                    let parent = dp
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| self.current_local_dir());
                    self.start_inspect(ctx, dp, parent, None, false);
                } else if let Some(parent) = dp.parent() {
                    self.navigate_local(parent.to_path_buf(), true);
                    self.selected.insert(dp.display().to_string());
                }
            } else if let Some(ep) = hit.archive_entry {
                if let BrowserLocation::Archive { info, .. } = self.location.clone() {
                    let pw = self.archive_password.clone();
                    self.start_view_entry(ctx, info.path, ep, pw);
                }
            }
        }

        if close {
            self.find_modal = None;
        } else {
            self.find_modal = Some(modal);
        }
    }

    fn render_info_modal(&mut self, ctx: &egui::Context) {
        let Some(info) = self.info_modal.clone() else {
            return;
        };
        let p = self.palette();
        let mut close = false;

        egui::Window::new(format!("Info — {}", info.title))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(450.0, 0.0))
            .show(ctx, |ui| {
                let row = |ui: &mut egui::Ui, k: &str, v: String| {
                    ui.horizontal(|ui| {
                        ui.allocate_ui(Vec2::new(110.0, 18.0), |ui| {
                            ui.label(RichText::new(k).size(12.0).color(p.muted));
                        });
                        ui.add(egui::Label::new(RichText::new(v).size(12.0).color(p.text)).wrap());
                    });
                };

                row(ui, "Type", info.kind.clone());
                row(ui, "Location", info.location.clone());
                row(ui, "Contents", format!("{} files, {} folders", info.files, info.folders));
                row(ui, "Unpacked Size", format_bytes(info.unpacked));
                if let Some(pk) = info.packed {
                    row(
                        ui,
                        "Packed Size",
                        format!(
                            "{} ({} saved)",
                            format_bytes(pk),
                            format_savings(info.unpacked, Some(pk))
                        ),
                    );
                }
                row(
                    ui,
                    "Encrypted",
                    if info.encrypted { "Yes" } else { "No" }.into(),
                );
                if let Some(sha) = &info.sha256 {
                    ui.add_space(6.0);
                    ui.label(RichText::new("SHA-256").size(11.5).color(p.muted));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(sha)
                                    .font(FontId::monospace(10.5))
                                    .color(p.text),
                            )
                            .selectable(true)
                            .wrap(),
                        );
                        if ui.button("Copy").clicked() {
                            ctx.copy_text(sha.clone());
                        }
                    });
                }

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
            });

        if close {
            self.info_modal = None;
        }
    }

    fn render_delete_modal(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.delete_modal.clone() else {
            return;
        };
        let p = self.palette();
        let mut close = false;
        let mut confirm = false;

        egui::Window::new("Confirm Delete")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(400.0, 0.0))
            .show(ctx, |ui| {
                let scope = if modal.is_archive {
                    "Remove these entries from the ZIP archive?"
                } else {
                    "Permanently delete these items from disk?"
                };
                ui.label(RichText::new(scope).size(13.0).color(p.text));
                ui.add_space(6.0);
                for item in modal.items.iter().take(6) {
                    ui.label(RichText::new(format!("• {item}")).size(12.0).color(p.muted));
                }
                if modal.items.len() > 6 {
                    ui.label(
                        RichText::new(format!("… and {} more", modal.items.len() - 6))
                            .size(11.5)
                            .color(p.muted),
                    );
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let del = egui::Button::new(
                            RichText::new("Delete").color(Color32::WHITE).strong(),
                        )
                        .fill(p.danger)
                        .stroke(Stroke::NONE);
                        if ui.add(del).clicked() {
                            confirm = true;
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            });

        if confirm {
            if modal.is_archive {
                if let Some(arch) = modal.archive_path {
                    let set: HashSet<String> = modal.items.into_iter().collect();
                    match delete_zip_entries(&arch, &set) {
                        Ok(n) => {
                            self.selected.clear();
                            self.set_toast(ToastKind::Success, format!("Removed {n} entries from ZIP."));
                            self.refresh_current(ctx);
                        }
                        Err(e) => self.set_toast(ToastKind::Error, format!("Delete failed: {e}")),
                    }
                }
            } else {
                let mut ok = 0usize;
                for path in modal.disk_paths {
                    let res = if path.is_dir() {
                        fs::remove_dir_all(&path)
                    } else {
                        fs::remove_file(&path)
                    };
                    if res.is_ok() {
                        ok += 1;
                    }
                }
                self.selected.clear();
                self.set_toast(ToastKind::Success, format!("Deleted {ok} item(s)."));
                self.refresh_current(ctx);
            }
        }
        if close {
            self.delete_modal = None;
        }
    }

    fn render_wizard_modal(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.wizard_modal.clone() else {
            return;
        };
        let p = self.palette();
        let mut close = false;
        let mut next_action: Option<bool> = None;

        egui::Window::new("OpenRAR Wizard")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(400.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("What would you like to do?")
                        .size(13.5)
                        .strong()
                        .color(p.text),
                );
                ui.add_space(10.0);
                ui.radio_value(&mut modal.mode_unpack, true, "Unpack an archive (RAR, ZIP, 7Z, TAR, GZ)");
                ui.radio_value(&mut modal.mode_unpack, false, "Create a new archive (ZIP, 7Z, TAR.GZ, TAR)");
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let go = egui::Button::new(
                            RichText::new("Continue").color(p.accent_text).strong(),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE);
                        if ui.add(go).clicked() {
                            next_action = Some(modal.mode_unpack);
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            });

        if let Some(unpack) = next_action {
            if unpack {
                self.trigger_extract_action(ctx);
            } else {
                self.trigger_add_action();
            }
        }
        if close {
            self.wizard_modal = None;
        } else {
            self.wizard_modal = Some(modal);
        }
    }

    fn render_update_banner(&mut self, ui: &mut egui::Ui) {
        let Some(info) = self.update_available.clone() else {
            return;
        };
        let p = self.palette();
        let ctx = ui.ctx().clone();
        Frame::new()
            .fill(p.selected)
            .stroke(Stroke::new(1.0, p.accent))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "OpenRAR {} is available (installed v{APP_VERSION})",
                            info.version
                        ))
                        .size(12.5)
                        .strong()
                        .color(p.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("×").color(p.muted)).frame(false))
                            .clicked()
                        {
                            self.update_available = None;
                        }
                        let btn = egui::Button::new(
                            RichText::new("Update Now").color(p.accent_text).strong(),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE);
                        if ui.add_enabled(!self.is_busy(), btn).clicked() {
                            self.start_update_download(&ctx, info);
                        }
                    });
                });
            });
        ui.add_space(6.0);
    }

    fn render_update_modal(&mut self, ctx: &egui::Context) {
        if !self.show_update_modal {
            return;
        }
        let p = self.palette();
        let mut close = false;
        let mut start_check = false;
        let mut start_download: Option<UpdateInfo> = None;

        egui::Window::new("OpenRAR Updates & About")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(430.0, 0.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.logo_texture {
                        ui.image(egui::load::SizedTexture::new(tex.id(), Vec2::new(44.0, 44.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!("OpenRAR v{APP_VERSION}"))
                                .size(15.5)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new("Fast, open-source Fluent archive & file manager built in Rust.")
                                .size(11.5)
                                .color(p.muted),
                        );
                    });
                });

                ui.add_space(6.0);
                Frame::new()
                    .fill(p.zebra)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("About")
                                .size(12.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new("Formats: RAR (RAR4/5) · ZIP · 7Z · TAR · TAR.GZ · GZ")
                                .size(11.5)
                                .color(p.muted),
                        );
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("License: MIT  ·  ").size(11.5).color(p.muted));
                            ui.hyperlink_to(
                                RichText::new("GitHub Repository").size(11.5),
                                "https://github.com/MenukaDeshan/OpenRAR",
                            );
                        });
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.label(
                    RichText::new("Updates")
                        .size(12.5)
                        .strong()
                        .color(p.text),
                );
                if let Some(msg) = &self.update_status_msg {
                    ui.label(RichText::new(msg).size(12.0).color(p.accent));
                }
                ui.add_space(4.0);
                if ui
                    .checkbox(
                        &mut self.update_settings.auto_check,
                        "Check for updates automatically on startup",
                    )
                    .changed()
                {
                    let _ = save_settings(&self.update_settings);
                }

                if let Some(info) = &self.update_available {
                    ui.add_space(8.0);
                    Frame::new()
                        .fill(p.zebra)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("Release {}", info.version))
                                    .size(12.5)
                                    .strong()
                                    .color(p.text),
                            );
                            ui.label(RichText::new(&info.notes).size(11.5).color(p.muted));
                        });
                }

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if let Some(info) = self.update_available.clone() {
                        let dl = egui::Button::new(
                            RichText::new("Download & Install")
                                .color(p.accent_text)
                                .strong(),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE);
                        if ui.add_enabled(!self.is_busy(), dl).clicked() {
                            start_download = Some(info);
                        }
                    }
                    if ui
                        .add_enabled(self.update_rx.is_none(), egui::Button::new("Check Now"))
                        .clicked()
                    {
                        let _ = save_settings(&self.update_settings);
                        start_check = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
            });

        if start_check {
            self.start_update_check(ctx, false);
        }
        if let Some(info) = start_download {
            self.start_update_download(ctx, info);
        }
        if close {
            self.show_update_modal = false;
        }
    }

    fn render_shell_modal(&mut self, ctx: &egui::Context) {
        if !self.show_shell_modal {
            return;
        }
        let p = self.palette();
        let mut close = false;

        egui::Window::new("Windows 11 Explorer Context Menu")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(470.0, 0.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Windows 11 Top-Level Menu:")
                            .size(12.0)
                            .color(p.muted),
                    );
                    let (t, c) = if self.shell_status.win11_modern_installed {
                        ("Installed (OpenRAR >)", p.success)
                    } else {
                        ("Not registered", p.muted)
                    };
                    ui.label(RichText::new(t).size(12.0).strong().color(c));
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Classic Right-Click Menu:")
                            .size(12.0)
                            .color(p.muted),
                    );
                    let (t, c) = if self.shell_status.classic_installed {
                        ("Installed (per-user)", p.success)
                    } else {
                        ("Not installed", p.muted)
                    };
                    ui.label(RichText::new(t).size(12.0).strong().color(c));
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Registers OpenRAR's native Windows 11 IExplorerCommand shell extension (OpenRAR > Add to archive..., Add to \"<name>.zip\", Add to \"<name>.7z\", Extract Here, Extract to subfolder) plus classic HKCU menu fallback.",
                    )
                    .size(12.0)
                    .color(p.muted),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let install_btn = egui::Button::new(
                        RichText::new("Install Context Menu").color(p.accent_text).strong(),
                    )
                    .fill(p.accent)
                    .stroke(Stroke::NONE);
                    if ui.add(install_btn).clicked() {
                        match install_context_menu() {
                            Ok(rep) => {
                                self.shell_status = shell_integration_status();
                                if rep.win11_modern_ok {
                                    self.set_toast(
                                        ToastKind::Success,
                                        "Windows 11 top-level & classic OpenRAR right-click menus installed.",
                                    );
                                } else if let Some(note) = rep.win11_note {
                                    self.set_toast(ToastKind::Success, note);
                                }
                            }
                            Err(e) => self.set_toast(ToastKind::Error, e),
                        }
                    }
                    if (self.shell_status.classic_installed
                        || self.shell_status.win11_modern_installed)
                        && ui.button("Remove").clicked()
                    {
                        uninstall_context_menu();
                        self.shell_status = shell_integration_status();
                        self.set_toast(ToastKind::Success, "OpenRAR context menus removed.");
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
            });

        if close {
            self.show_shell_modal = false;
        }
    }

    fn render_about_modal(&mut self, ctx: &egui::Context) {
        if !self.show_about_modal {
            return;
        }
        let p = self.palette();
        let mut close = false;
        egui::Window::new("About OpenRAR")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(380.0, 0.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.logo_texture {
                        ui.image(egui::load::SizedTexture::new(tex.id(), Vec2::new(48.0, 48.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(format!("OpenRAR v{APP_VERSION}")).size(16.0).strong().color(p.text));
                        ui.label(RichText::new("Fast, open-source Fluent archive manager").size(11.5).color(p.muted));
                    });
                });
                ui.label(
                    RichText::new("Minimal, fast, open-source archive & file manager built in Rust.")
                        .size(12.0)
                        .color(p.muted),
                );
                ui.add_space(10.0);
                ui.label(RichText::new("Shortcuts").size(12.0).strong().color(p.text));
                for line in [
                    "Ctrl+O   Open archive",
                    "Ctrl+N   Add to archive",
                    "Ctrl+E   Extract archive",
                    "Ctrl+F   Find files",
                    "Ctrl+L   Edit address bar",
                    "F5       Refresh",
                    "Del      Delete selected",
                    "Bksp     Go up / exit archive",
                ] {
                    ui.label(RichText::new(line).font(FontId::monospace(11.5)).color(p.muted));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
            });
        if close {
            self.show_about_modal = false;
        }
    }

    fn render_drag_overlay(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        let p = self.palette();
        let rect = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("drop_overlay"),
        ));
        painter.rect_filled(
            rect,
            0.0,
            Color32::from_rgba_unmultiplied(p.canvas.r(), p.canvas.g(), p.canvas.b(), 205),
        );
        painter.rect_stroke(
            rect.shrink(16.0),
            CornerRadius::same(12),
            Stroke::new(2.0, p.accent),
            StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Drop archive to inspect, folder to browse, or files to compress",
            FontId::proportional(17.0),
            p.text,
        );
    }
}

fn paint_inline_icon(ui: &mut egui::Ui, icon: UiIcon, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_ui_icon(ui.painter(), rect, icon, color);
}

fn vector_icon_button(
    ui: &mut egui::Ui,
    icon: UiIcon,
    size: Vec2,
    enabled: bool,
    active: bool,
    p: Palette,
) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if !enabled {
        Color32::TRANSPARENT
    } else if active || resp.hovered() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    let color = if !enabled {
        Color32::from_rgba_unmultiplied(p.muted.r(), p.muted.g(), p.muted.b(), 105)
    } else if active {
        p.accent
    } else if resp.hovered() {
        p.text
    } else {
        p.muted
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(14.0));
    paint_ui_icon(ui.painter(), icon_rect, icon, color);
    resp
}

fn progress_pill_button(
    ui: &mut egui::Ui,
    icon: UiIcon,
    label: &str,
    accent: Color32,
    p: Palette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(66.0, 48.0), Sense::click());
    let circle_center = Pos2::new(rect.center().x, rect.top() + 16.0);
    let bg = if resp.hovered() {
        accent
    } else {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 40)
    };
    let fg = if resp.hovered() { Color32::WHITE } else { accent };
    ui.painter().circle_filled(circle_center, 13.0, bg);
    let icon_rect = Rect::from_center_size(circle_center, Vec2::splat(13.0));
    paint_ui_icon(ui.painter(), icon_rect, icon, fg);
    ui.painter().text(
        Pos2::new(rect.center().x, rect.bottom() - 8.0),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        p.muted,
    );
    resp.clicked()
}

fn replace_archive_extension(path_str: &str, new_ext: &str) -> String {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_lowercase();
    for suffix in [".tar.gz", ".tgz", ".zip", ".7z", ".tar", ".rar", ".gz"] {
        if lower.ends_with(suffix) {
            let base = &trimmed[..trimmed.len() - suffix.len()];
            return format!("{base}.{new_ext}");
        }
    }
    format!("{trimmed}.{new_ext}")
}

impl eframe::App for OpenRarApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_worker(&ctx);
        self.handle_dropped_files(&ctx);
        self.handle_shortcuts(&ctx);

        self.render_menu_bar(ui);
        self.render_toolbar(ui);
        self.render_status_bar(ui);

        let p = self.palette();
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.canvas)
                    .inner_margin(Margin::symmetric(16, 6)),
            )
            .show(ui, |ui| {
                self.render_address_bar(ui);
                ui.add_space(8.0);
                self.render_update_banner(ui);
                self.render_toast(ui);
                self.render_file_view(ui);
            });

        self.render_modals(&ctx);
        self.render_drag_overlay(&ctx);
    }
}
