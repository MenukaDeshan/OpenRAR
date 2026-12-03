use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

use eframe::egui::{self, Color32, ColorImage, CornerRadius, Pos2, Rect, Stroke, StrokeKind, Vec2};
use image::imageops::FilterType;

use crate::archive::ArchiveFormat;

const EMBEDDED_LOGO_PNG: &[u8] = include_bytes!("../assets/openrar-logo.png");
const EMBEDDED_LOGO_ICO: &[u8] = include_bytes!("../assets/openrar.ico");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarIcon {
    Add,
    Extract,
    Test,
    Find,
    Wizard,
    View,
    Info,
    Delete,
    Repair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileIcon {
    ParentDir,
    Folder,
    Archive,
    Pdf,
    Word,
    Sheet,
    Code,
    Image,
    Text,
    Generic,
}

impl FileIcon {
    pub fn from_name(name: &str, is_dir: bool) -> Self {
        if is_dir {
            return Self::Folder;
        }
        let path = Path::new(name);
        if ArchiveFormat::detect(path).is_some() {
            return Self::Archive;
        }
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_lowercase())
            .as_deref()
        {
            Some("pdf") => Self::Pdf,
            Some("doc" | "docx" | "rtf" | "odt") => Self::Word,
            Some("xls" | "xlsx" | "csv" | "ods") => Self::Sheet,
            Some(
                "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "go" | "c" | "cpp" | "h" | "java"
                | "cs" | "json" | "toml" | "yaml" | "yml" | "html" | "css" | "scss" | "sql"
                | "sh" | "ps1" | "xml",
            ) => Self::Code,
            Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico") => Self::Image,
            Some("txt" | "md" | "log" | "env" | "gitignore" | "ini" | "cfg") => Self::Text,
            _ => Self::Generic,
        }
    }
}

/// Paint a crisp, simple multi-color vector icon for the toolbar (Fluent duotone/tri-color).
pub fn paint_toolbar_icon(painter: &egui::Painter, rect: Rect, kind: ToolbarIcon, enabled: bool) {
    let alpha = if enabled { 255 } else { 105 };
    let c = |r: u8, g: u8, b: u8| Color32::from_rgba_unmultiplied(r, g, b, alpha);

    let sky = c(147, 197, 253);
    let blue = c(0, 120, 212);
    let deep = c(0, 82, 155);
    let amber = c(242, 98, 56);
    let gold = c(255, 163, 71);
    let emerald = c(15, 169, 123);
    let mint = c(52, 211, 153);
    let coral = c(239, 68, 68);
    let rose = c(252, 165, 165);
    let indigo = c(99, 102, 241);
    let white = c(255, 255, 255);

    let cx = rect.center().x;
    let cy = rect.center().y;
    let s = rect.width().min(rect.height());
    let u = s / 24.0;

    match kind {
        ToolbarIcon::Add => {
            painter.circle_filled(Pos2::new(cx, cy), 9.5 * u, sky);
            painter.circle_filled(Pos2::new(cx, cy), 7.2 * u, blue);
            let bar = Stroke::new(2.1 * u, white);
            painter.line_segment(
                [Pos2::new(cx - 3.6 * u, cy), Pos2::new(cx + 3.6 * u, cy)],
                bar,
            );
            painter.line_segment(
                [Pos2::new(cx, cy - 3.6 * u), Pos2::new(cx, cy + 3.6 * u)],
                bar,
            );
            painter.circle_filled(Pos2::new(cx + 6.5 * u, cy - 6.5 * u), 2.4 * u, emerald);
        }
        ToolbarIcon::Extract => {
            let tray = Rect::from_min_max(
                Pos2::new(cx - 8.5 * u, cy + 0.5 * u),
                Pos2::new(cx + 8.5 * u, cy + 8.5 * u),
            );
            painter.rect_filled(tray, CornerRadius::same((3.0 * u) as u8), blue);
            let lip = Rect::from_min_max(
                Pos2::new(cx - 8.5 * u, cy - 1.2 * u),
                Pos2::new(cx - 1.5 * u, cy + 2.2 * u),
            );
            painter.rect_filled(lip, CornerRadius::same((2.0 * u) as u8), sky);
            let arrow_stroke = Stroke::new(2.2 * u, amber);
            painter.line_segment(
                [Pos2::new(cx, cy + 3.5 * u), Pos2::new(cx, cy - 7.5 * u)],
                arrow_stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - 4.0 * u, cy - 3.8 * u),
                    Pos2::new(cx, cy - 7.8 * u),
                ],
                arrow_stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + 4.0 * u, cy - 3.8 * u),
                    Pos2::new(cx, cy - 7.8 * u),
                ],
                arrow_stroke,
            );
        }
        ToolbarIcon::Test => {
            let board = Rect::from_min_max(
                Pos2::new(cx - 7.2 * u, cy - 7.0 * u),
                Pos2::new(cx + 7.2 * u, cy + 9.0 * u),
            );
            painter.rect_filled(board, CornerRadius::same((3.0 * u) as u8), sky);
            let clip = Rect::from_min_max(
                Pos2::new(cx - 3.8 * u, cy - 9.2 * u),
                Pos2::new(cx + 3.8 * u, cy - 5.2 * u),
            );
            painter.rect_filled(clip, CornerRadius::same((2.0 * u) as u8), deep);
            let check = Stroke::new(2.2 * u, emerald);
            painter.line_segment(
                [
                    Pos2::new(cx - 3.4 * u, cy + 1.4 * u),
                    Pos2::new(cx - 0.8 * u, cy + 4.0 * u),
                ],
                check,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - 0.8 * u, cy + 4.0 * u),
                    Pos2::new(cx + 4.0 * u, cy - 1.4 * u),
                ],
                check,
            );
        }
        ToolbarIcon::Find => {
            let lens_center = Pos2::new(cx - 1.8 * u, cy - 1.8 * u);
            painter.circle_filled(lens_center, 6.2 * u, sky);
            painter.circle_stroke(lens_center, 6.2 * u, Stroke::new(2.0 * u, blue));
            painter.line_segment(
                [
                    Pos2::new(cx + 2.8 * u, cy + 2.8 * u),
                    Pos2::new(cx + 8.2 * u, cy + 8.2 * u),
                ],
                Stroke::new(2.6 * u, amber),
            );
        }
        ToolbarIcon::Wizard => {
            painter.line_segment(
                [
                    Pos2::new(cx - 7.2 * u, cy + 7.2 * u),
                    Pos2::new(cx + 4.5 * u, cy - 4.5 * u),
                ],
                Stroke::new(2.5 * u, indigo),
            );
            painter.line_segment(
                [
                    Pos2::new(cx + 1.5 * u, cy - 1.5 * u),
                    Pos2::new(cx + 4.8 * u, cy - 4.8 * u),
                ],
                Stroke::new(2.6 * u, gold),
            );
            let sp = Stroke::new(1.5 * u, amber);
            let star = |center: Pos2, r: f32| {
                painter.line_segment(
                    [Pos2::new(center.x - r, center.y), Pos2::new(center.x + r, center.y)],
                    sp,
                );
                painter.line_segment(
                    [Pos2::new(center.x, center.y - r), Pos2::new(center.x, center.y + r)],
                    sp,
                );
            };
            star(Pos2::new(cx - 4.2 * u, cy - 5.2 * u), 2.5 * u);
            star(Pos2::new(cx + 6.5 * u, cy + 2.0 * u), 2.0 * u);
            painter.circle_filled(Pos2::new(cx + 5.8 * u, cy - 6.8 * u), 1.4 * u, sky);
        }
        ToolbarIcon::View => {
            let outer = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(18.0 * u, 11.5 * u));
            painter.rect_filled(outer, CornerRadius::same((6.0 * u) as u8), sky);
            painter.circle_filled(Pos2::new(cx, cy), 4.2 * u, blue);
            painter.circle_filled(Pos2::new(cx, cy), 2.0 * u, deep);
            painter.circle_filled(Pos2::new(cx + 1.2 * u, cy - 1.2 * u), 1.0 * u, white);
        }
        ToolbarIcon::Info => {
            painter.circle_filled(Pos2::new(cx, cy), 9.2 * u, sky);
            painter.circle_filled(Pos2::new(cx, cy), 7.4 * u, blue);
            painter.circle_filled(Pos2::new(cx, cy - 3.6 * u), 1.35 * u, gold);
            painter.line_segment(
                [Pos2::new(cx, cy - 0.6 * u), Pos2::new(cx, cy + 4.5 * u)],
                Stroke::new(2.2 * u, white),
            );
        }
        ToolbarIcon::Delete => {
            let lid = Rect::from_min_max(
                Pos2::new(cx - 7.5 * u, cy - 6.8 * u),
                Pos2::new(cx + 7.5 * u, cy - 4.4 * u),
            );
            painter.rect_filled(lid, CornerRadius::same((1.5 * u) as u8), coral);
            let handle = Rect::from_min_max(
                Pos2::new(cx - 2.6 * u, cy - 9.0 * u),
                Pos2::new(cx + 2.6 * u, cy - 6.8 * u),
            );
            painter.rect_filled(handle, CornerRadius::same((1.5 * u) as u8), coral);
            let body = Rect::from_min_max(
                Pos2::new(cx - 6.0 * u, cy - 3.6 * u),
                Pos2::new(cx + 6.0 * u, cy + 8.5 * u),
            );
            painter.rect_filled(body, CornerRadius::same((2.5 * u) as u8), rose);
            let rib = Stroke::new(1.5 * u, coral);
            painter.line_segment(
                [Pos2::new(cx - 2.2 * u, cy - 1.2 * u), Pos2::new(cx - 2.2 * u, cy + 5.6 * u)],
                rib,
            );
            painter.line_segment(
                [Pos2::new(cx + 2.2 * u, cy - 1.2 * u), Pos2::new(cx + 2.2 * u, cy + 5.6 * u)],
                rib,
            );
        }
        ToolbarIcon::Repair => {
            let box_rect = Rect::from_min_max(
                Pos2::new(cx - 7.8 * u, cy - 6.8 * u),
                Pos2::new(cx + 7.8 * u, cy + 7.8 * u),
            );
            painter.rect_filled(box_rect, CornerRadius::same((3.0 * u) as u8), sky);
            let band = Rect::from_min_max(
                Pos2::new(cx - 7.8 * u, cy - 2.0 * u),
                Pos2::new(cx + 7.8 * u, cy + 2.2 * u),
            );
            painter.rect_filled(band, CornerRadius::ZERO, mint);
            painter.line_segment(
                [
                    Pos2::new(cx - 3.5 * u, cy + 4.5 * u),
                    Pos2::new(cx + 4.2 * u, cy - 3.2 * u),
                ],
                Stroke::new(2.4 * u, emerald),
            );
            painter.circle_filled(Pos2::new(cx + 4.5 * u, cy - 3.5 * u), 2.5 * u, amber);
            painter.circle_filled(Pos2::new(cx + 4.5 * u, cy - 3.5 * u), 1.0 * u, white);
        }
    }
}

/// Paint a crisp, multi-color file/folder icon inside `rect`.
pub fn paint_file_icon(painter: &egui::Painter, rect: Rect, kind: FileIcon) {
    let cx = rect.center().x;
    let cy = rect.center().y;
    let s = rect.width().min(rect.height());
    let u = s / 18.0;

    match kind {
        FileIcon::ParentDir => {
            let back = Rect::from_min_max(
                Pos2::new(cx - 7.5 * u, cy - 5.5 * u),
                Pos2::new(cx + 0.5 * u, cy - 2.5 * u),
            );
            painter.rect_filled(back, CornerRadius::same((2.0 * u) as u8), Color32::from_rgb(217, 119, 6));
            let front = Rect::from_min_max(
                Pos2::new(cx - 7.5 * u, cy - 3.2 * u),
                Pos2::new(cx + 7.5 * u, cy + 6.5 * u),
            );
            painter.rect_filled(front, CornerRadius::same((2.5 * u) as u8), Color32::from_rgb(251, 191, 36));
            let st = Stroke::new(1.7 * u, Color32::from_rgb(0, 82, 155));
            painter.line_segment([Pos2::new(cx, cy + 4.2 * u), Pos2::new(cx, cy - 1.2 * u)], st);
            painter.line_segment([Pos2::new(cx - 2.6 * u, cy + 1.2 * u), Pos2::new(cx, cy - 1.4 * u)], st);
            painter.line_segment([Pos2::new(cx + 2.6 * u, cy + 1.2 * u), Pos2::new(cx, cy - 1.4 * u)], st);
        }
        FileIcon::Folder => {
            let tab = Rect::from_min_max(
                Pos2::new(cx - 7.5 * u, cy - 5.8 * u),
                Pos2::new(cx - 0.5 * u, cy - 2.4 * u),
            );
            painter.rect_filled(tab, CornerRadius::same((2.0 * u) as u8), Color32::from_rgb(234, 154, 24));
            let body = Rect::from_min_max(
                Pos2::new(cx - 7.5 * u, cy - 3.2 * u),
                Pos2::new(cx + 7.5 * u, cy + 6.4 * u),
            );
            painter.rect_filled(body, CornerRadius::same((2.5 * u) as u8), Color32::from_rgb(252, 200, 56));
            painter.line_segment(
                [Pos2::new(cx - 6.5 * u, cy - 2.4 * u), Pos2::new(cx + 6.5 * u, cy - 2.4 * u)],
                Stroke::new(1.0 * u, Color32::from_rgb(254, 230, 138)),
            );
        }
        FileIcon::Archive => {
            // Harmonized 1:1 with the OpenRAR brand logo (Cobalt / Emerald / Coral-Amber + Slate strap + Platinum buckle)
            let top = Rect::from_min_max(
                Pos2::new(cx - 6.8 * u, cy - 6.6 * u),
                Pos2::new(cx + 6.8 * u, cy - 2.4 * u),
            );
            let mid = Rect::from_min_max(
                Pos2::new(cx - 6.4 * u, cy - 2.0 * u),
                Pos2::new(cx + 7.2 * u, cy + 2.2 * u),
            );
            let bot = Rect::from_min_max(
                Pos2::new(cx - 6.8 * u, cy + 2.6 * u),
                Pos2::new(cx + 6.8 * u, cy + 6.8 * u),
            );
            painter.rect_filled(top, CornerRadius::same((2.0 * u) as u8), Color32::from_rgb(0, 120, 212));
            painter.rect_filled(mid, CornerRadius::same((2.0 * u) as u8), Color32::from_rgb(15, 169, 123));
            painter.rect_filled(bot, CornerRadius::same((2.0 * u) as u8), Color32::from_rgb(242, 98, 56));
            let strap = Rect::from_min_max(
                Pos2::new(cx - 1.7 * u, cy - 7.0 * u),
                Pos2::new(cx + 1.7 * u, cy + 7.2 * u),
            );
            painter.rect_filled(strap, CornerRadius::same((1.2 * u) as u8), Color32::from_rgb(43, 55, 74));
            let buckle = Rect::from_min_max(
                Pos2::new(cx - 2.2 * u, cy - 1.7 * u),
                Pos2::new(cx + 2.2 * u, cy + 1.7 * u),
            );
            painter.rect_filled(buckle, CornerRadius::same((1.0 * u) as u8), Color32::from_rgb(232, 240, 248));
            let inner = Rect::from_min_max(
                Pos2::new(cx - 1.1 * u, cy - 0.8 * u),
                Pos2::new(cx + 1.1 * u, cy + 0.8 * u),
            );
            painter.rect_filled(inner, CornerRadius::ZERO, Color32::from_rgb(23, 32, 48));
        }
        FileIcon::Pdf => paint_doc_icon(
            painter,
            cx,
            cy,
            u,
            Color32::from_rgb(239, 68, 68),
            Color32::from_rgb(254, 202, 202),
        ),
        FileIcon::Word => paint_doc_icon(
            painter,
            cx,
            cy,
            u,
            Color32::from_rgb(0, 120, 212),
            Color32::from_rgb(191, 219, 254),
        ),
        FileIcon::Sheet => paint_doc_icon(
            painter,
            cx,
            cy,
            u,
            Color32::from_rgb(15, 169, 123),
            Color32::from_rgb(167, 243, 208),
        ),
        FileIcon::Code => paint_doc_icon(
            painter,
            cx,
            cy,
            u,
            Color32::from_rgb(99, 102, 241),
            Color32::from_rgb(199, 210, 254),
        ),
        FileIcon::Image => {
            let frame = Rect::from_min_max(
                Pos2::new(cx - 6.8 * u, cy - 5.8 * u),
                Pos2::new(cx + 6.8 * u, cy + 5.8 * u),
            );
            painter.rect_filled(frame, CornerRadius::same((2.0 * u) as u8), Color32::from_rgb(224, 242, 254));
            painter.rect_stroke(
                frame,
                CornerRadius::same((2.0 * u) as u8),
                Stroke::new(1.2 * u, Color32::from_rgb(56, 189, 248)),
                StrokeKind::Inside,
            );
            painter.circle_filled(
                Pos2::new(cx - 2.6 * u, cy - 2.0 * u),
                1.7 * u,
                Color32::from_rgb(255, 163, 71),
            );
            let hill = Rect::from_min_max(
                Pos2::new(cx - 5.4 * u, cy + 1.2 * u),
                Pos2::new(cx + 5.4 * u, cy + 4.8 * u),
            );
            painter.rect_filled(hill, CornerRadius::same((1.5 * u) as u8), Color32::from_rgb(15, 169, 123));
        }
        FileIcon::Text => paint_doc_icon(
            painter,
            cx,
            cy,
            u,
            Color32::from_rgb(100, 116, 139),
            Color32::from_rgb(203, 213, 225),
        ),
        FileIcon::Generic => paint_doc_icon(
            painter,
            cx,
            cy,
            u,
            Color32::from_rgb(148, 163, 184),
            Color32::from_rgb(226, 232, 240),
        ),
    }
}

fn paint_doc_icon(
    painter: &egui::Painter,
    cx: f32,
    cy: f32,
    u: f32,
    accent: Color32,
    tint: Color32,
) {
    let page = Rect::from_min_max(
        Pos2::new(cx - 5.8 * u, cy - 7.0 * u),
        Pos2::new(cx + 5.8 * u, cy + 7.0 * u),
    );
    painter.rect_filled(page, CornerRadius::same((2.0 * u) as u8), tint);
    let badge = Rect::from_min_max(
        Pos2::new(cx - 5.8 * u, cy - 7.0 * u),
        Pos2::new(cx + 5.8 * u, cy - 1.6 * u),
    );
    painter.rect_filled(badge, CornerRadius::same((2.0 * u) as u8), accent);
    let line = Stroke::new(1.3 * u, accent);
    painter.line_segment(
        [Pos2::new(cx - 3.4 * u, cy + 1.2 * u), Pos2::new(cx + 3.4 * u, cy + 1.2 * u)],
        line,
    );
    painter.line_segment(
        [Pos2::new(cx - 3.4 * u, cy + 4.0 * u), Pos2::new(cx + 1.6 * u, cy + 4.0 * u)],
        line,
    );
}

/// Write the embedded multi-resolution Windows `.ico` (16/24/32/48/64/256) for Explorer context menus.
/// Write the embedded OpenRAR PNG icon (used for Linux desktop integration).
pub fn write_app_png(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = File::create(path)?;
    f.write_all(EMBEDDED_LOGO_PNG)?;
    Ok(())
}

pub fn write_app_ico(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = File::create(path)?;
    f.write_all(EMBEDDED_LOGO_ICO)?;
    Ok(())
}

/// Build crisp 64x64 RGBA `egui::IconData` from the Creative Director's embedded OpenRAR logo PNG.
pub fn window_icon_data() -> egui::IconData {
    if let Ok(img) = image::load_from_memory(EMBEDDED_LOGO_PNG) {
        let resized = img.resize_exact(64, 64, FilterType::Lanczos3).to_rgba8();
        return egui::IconData {
            rgba: resized.into_raw(),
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

/// Load a crisp 128x128 `egui::TextureHandle` of the OpenRAR brand logo for the UI & About dialog.
pub fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(EMBEDDED_LOGO_PNG).ok()?;
    let resized = img.resize_exact(128, 128, FilterType::Lanczos3).to_rgba8();
    let color_image = ColorImage::from_rgba_unmultiplied([128, 128], resized.as_raw());
    Some(ctx.load_texture("openrar_brand_logo", color_image, egui::TextureOptions::LINEAR))
}

/// Crisp vector UI chrome icons painted directly on `egui::Painter`
/// (zero font-glyph fallback / missing-character tofu boxes across Windows, macOS, and Linux).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiIcon {
    Back,
    Forward,
    Up,
    ChevronRight,
    ChevronDown,
    Edit,
    ViewList,
    ViewGrid,
    SortAsc,
    SortDesc,
    StatusDot,
    Play,
    Pause,
    Close,
}

pub fn paint_ui_icon(painter: &egui::Painter, rect: Rect, icon: UiIcon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let u = s / 16.0;
    let stroke = Stroke::new((1.5 * u).max(1.25), color);

    match icon {
        UiIcon::Back => {
            let p1 = Pos2::new(c.x + 2.2 * u, c.y - 4.2 * u);
            let p2 = Pos2::new(c.x - 2.2 * u, c.y);
            let p3 = Pos2::new(c.x + 2.2 * u, c.y + 4.2 * u);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
        }
        UiIcon::Forward => {
            let p1 = Pos2::new(c.x - 2.2 * u, c.y - 4.2 * u);
            let p2 = Pos2::new(c.x + 2.2 * u, c.y);
            let p3 = Pos2::new(c.x - 2.2 * u, c.y + 4.2 * u);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
        }
        UiIcon::Up => {
            let top = Pos2::new(c.x, c.y - 4.6 * u);
            let bot = Pos2::new(c.x, c.y + 4.8 * u);
            let l = Pos2::new(c.x - 3.6 * u, c.y - 1.0 * u);
            let r = Pos2::new(c.x + 3.6 * u, c.y - 1.0 * u);
            painter.line_segment([top, bot], stroke);
            painter.line_segment([l, top], stroke);
            painter.line_segment([r, top], stroke);
        }
        UiIcon::ChevronRight => {
            let thin = Stroke::new((1.35 * u).max(1.15), color);
            let p1 = Pos2::new(c.x - 1.8 * u, c.y - 3.4 * u);
            let p2 = Pos2::new(c.x + 2.0 * u, c.y);
            let p3 = Pos2::new(c.x - 1.8 * u, c.y + 3.4 * u);
            painter.line_segment([p1, p2], thin);
            painter.line_segment([p2, p3], thin);
        }
        UiIcon::ChevronDown => {
            let p1 = Pos2::new(c.x - 3.8 * u, c.y - 1.8 * u);
            let p2 = Pos2::new(c.x, c.y + 2.2 * u);
            let p3 = Pos2::new(c.x + 3.8 * u, c.y - 1.8 * u);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
        }
        UiIcon::Edit => {
            let thin = Stroke::new((1.35 * u).max(1.15), color);
            let tip = Pos2::new(c.x - 4.4 * u, c.y + 4.4 * u);
            let body_bl = Pos2::new(c.x - 2.6 * u, c.y + 4.2 * u);
            let body_tl = Pos2::new(c.x - 4.2 * u, c.y + 2.6 * u);
            let top_l = Pos2::new(c.x + 1.8 * u, c.y - 3.6 * u);
            let top_r = Pos2::new(c.x + 3.6 * u, c.y - 1.8 * u);
            painter.line_segment([tip, body_bl], thin);
            painter.line_segment([tip, body_tl], thin);
            painter.line_segment([body_tl, top_l], thin);
            painter.line_segment([body_bl, top_r], thin);
            painter.line_segment([top_l, top_r], thin);
            painter.line_segment(
                [Pos2::new(c.x + 0.4 * u, c.y - 2.2 * u), Pos2::new(c.x + 2.2 * u, c.y - 0.4 * u)],
                thin,
            );
        }
        UiIcon::ViewList => {
            for dy in [-3.8_f32, 0.0, 3.8] {
                let y = c.y + dy * u;
                painter.circle_filled(Pos2::new(c.x - 4.6 * u, y), (1.0 * u).max(1.0), color);
                painter.line_segment(
                    [Pos2::new(c.x - 2.0 * u, y), Pos2::new(c.x + 5.2 * u, y)],
                    stroke,
                );
            }
        }
        UiIcon::ViewGrid => {
            let thin = Stroke::new((1.35 * u).max(1.15), color);
            let cell = 4.2 * u;
            let gap = 1.6 * u;
            for (dx, dy) in [
                (-cell - gap * 0.5, -cell - gap * 0.5),
                (gap * 0.5, -cell - gap * 0.5),
                (-cell - gap * 0.5, gap * 0.5),
                (gap * 0.5, gap * 0.5),
            ] {
                let r = Rect::from_min_size(Pos2::new(c.x + dx, c.y + dy), Vec2::splat(cell));
                painter.rect_stroke(r, CornerRadius::same(1), thin, StrokeKind::Inside);
            }
        }
        UiIcon::SortAsc => {
            let p1 = Pos2::new(c.x - 3.2 * u, c.y + 1.8 * u);
            let p2 = Pos2::new(c.x, c.y - 2.0 * u);
            let p3 = Pos2::new(c.x + 3.2 * u, c.y + 1.8 * u);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
        }
        UiIcon::SortDesc => {
            let p1 = Pos2::new(c.x - 3.2 * u, c.y - 1.8 * u);
            let p2 = Pos2::new(c.x, c.y + 2.0 * u);
            let p3 = Pos2::new(c.x + 3.2 * u, c.y - 1.8 * u);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
        }
        UiIcon::StatusDot => {
            painter.circle_filled(c, (3.6 * u).max(3.5), color);
        }
        UiIcon::Play => {
            let pts = vec![
                Pos2::new(c.x - 2.4 * u, c.y - 3.8 * u),
                Pos2::new(c.x + 3.8 * u, c.y),
                Pos2::new(c.x - 2.4 * u, c.y + 3.8 * u),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        UiIcon::Pause => {
            let bar_w = (2.1 * u).max(2.0);
            let bar_h = (7.4 * u).max(6.0);
            let left = Rect::from_center_size(Pos2::new(c.x - 2.3 * u, c.y), Vec2::new(bar_w, bar_h));
            let right = Rect::from_center_size(Pos2::new(c.x + 2.3 * u, c.y), Vec2::new(bar_w, bar_h));
            painter.rect_filled(left, CornerRadius::same(1), color);
            painter.rect_filled(right, CornerRadius::same(1), color);
        }
        UiIcon::Close => {
            let d = 3.6 * u;
            painter.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                stroke,
            );
        }
    }
}