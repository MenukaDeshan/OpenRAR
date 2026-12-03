#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use openrar::icons::window_icon_data;
use openrar::ui::{LaunchAction, OpenRarApp};

fn parse_launch_action() -> LaunchAction {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return LaunchAction::OpenDefault;
    }

    match args[0].as_str() {
        "--add" if args.len() >= 2 => {
            LaunchAction::AddDialog(args[1..].iter().map(PathBuf::from).collect())
        }
        "--quick-zip" if args.len() >= 2 => {
            LaunchAction::QuickZip(args[1..].iter().map(PathBuf::from).collect())
        }
        "--quick-7z" if args.len() >= 2 => {
            LaunchAction::Quick7z(args[1..].iter().map(PathBuf::from).collect())
        }
        "--extract-dialog" if args.len() >= 2 => {
            LaunchAction::ExtractDialog(PathBuf::from(&args[1]))
        }
        "--extract-here" if args.len() >= 2 => LaunchAction::ExtractHere(PathBuf::from(&args[1])),
        "--extract-folder" if args.len() >= 2 => {
            LaunchAction::ExtractSubfolder(PathBuf::from(&args[1]))
        }
        "--test" if args.len() >= 2 => LaunchAction::TestArchive(PathBuf::from(&args[1])),
        other => LaunchAction::OpenPath(PathBuf::from(other)),
    }
}

fn main() -> eframe::Result {
    let launch = parse_launch_action();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenRAR")
            .with_icon(Arc::new(window_icon_data()))
            .with_inner_size([1020.0, 660.0])
            .with_min_inner_size([760.0, 480.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "OpenRAR",
        options,
        Box::new(move |cc| Ok(Box::new(OpenRarApp::new(cc, launch)))),
    )
}
