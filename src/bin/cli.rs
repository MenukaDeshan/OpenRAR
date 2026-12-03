use std::path::{Path, PathBuf};
use std::process::ExitCode;

use openrar::archive::{
    create_archive, extract_archive, inspect_archive, test_archive, CompressionLevel, CreateFormat,
};
use openrar::format::{format_bytes, format_savings};

fn print_usage() {
    println!("OpenRAR CLI — minimal Rust archive utility\n");
    println!("Usage:");
    println!("  openrar-cli list <archive> [-p <password>]");
    println!("  openrar-cli extract <archive> [destination] [-p <password>] [--no-overwrite]");
    println!("  openrar-cli test <archive> [-p <password>]");
    println!("  openrar-cli create <output.(zip|7z|tar.gz|tar)> <source>... [--level store|fast|normal|best]");
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_usage();
        return ExitCode::SUCCESS;
    }

    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn parse_flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn positional_args(args: &[String], value_flags: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if value_flags.contains(&args[i].as_str()) {
            i += 2;
            continue;
        }
        if args[i].starts_with("--") {
            i += 1;
            continue;
        }
        out.push(args[i].clone());
        i += 1;
    }
    out
}

fn run(args: &[String]) -> Result<(), String> {
    let cmd = args[0].as_str();
    let rest = &args[1..];

    match cmd {
        "list" | "l" => {
            let password = parse_flag_value(rest, "-p").or_else(|| parse_flag_value(rest, "--password"));
            let pos = positional_args(rest, &["-p", "--password"]);
            let archive = pos.first().ok_or("missing <archive> path")?;
            let info = inspect_archive(Path::new(archive), password.as_deref())
                .map_err(|e| e.to_string())?;

            println!(
                "{} [{}] — {} files, {} -> {} ({} saved)",
                info.path.display(),
                info.format.label(),
                info.file_count(),
                format_bytes(info.total_unpacked()),
                format_bytes(info.file_size),
                format_savings(info.total_unpacked(), Some(info.file_size))
            );
            for e in &info.entries {
                let kind = if e.is_dir { "DIR " } else { "FILE" };
                let lock = if e.encrypted { "*" } else { " " };
                println!(
                    "  {kind}{lock} {:>10}  {}",
                    if e.is_dir { "-".into() } else { format_bytes(e.size) },
                    e.path
                );
            }
            Ok(())
        }
        "extract" | "x" => {
            let password = parse_flag_value(rest, "-p").or_else(|| parse_flag_value(rest, "--password"));
            let overwrite = !rest.iter().any(|a| a == "--no-overwrite");
            let pos = positional_args(rest, &["-p", "--password"]);
            let archive = PathBuf::from(pos.first().ok_or("missing <archive> path")?);
            let dest = pos
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    let stem = archive
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "extracted".into());
                    archive.parent().unwrap_or_else(|| Path::new(".")).join(stem)
                });

            let report = extract_archive(&archive, &dest, None, password.as_deref(), overwrite, |_| {})
                .map_err(|e| e.to_string())?;
            println!(
                "Extracted {} files ({}) to {}",
                report.files_extracted,
                format_bytes(report.bytes_extracted),
                report.destination.display()
            );
            Ok(())
        }
        "test" | "t" => {
            let password = parse_flag_value(rest, "-p").or_else(|| parse_flag_value(rest, "--password"));
            let pos = positional_args(rest, &["-p", "--password"]);
            let archive = pos.first().ok_or("missing <archive> path")?;
            let report = test_archive(Path::new(archive), password.as_deref(), |_| {})
                .map_err(|e| e.to_string())?;
            println!(
                "OK — {} files verified ({})",
                report.files_verified,
                format_bytes(report.bytes_verified)
            );
            Ok(())
        }
        "create" | "c" => {
            let level = match parse_flag_value(rest, "--level").as_deref() {
                Some("store") => CompressionLevel::Store,
                Some("fast") => CompressionLevel::Fast,
                Some("best") => CompressionLevel::Best,
                Some("normal") | None => CompressionLevel::Normal,
                Some(other) => return Err(format!("unknown compression level: {other}")),
            };
            let pos = positional_args(rest, &["--level"]);
            if pos.len() < 2 {
                return Err("usage: openrar-cli create <output> <source>...".into());
            }
            let output = PathBuf::from(&pos[0]);
            let format = CreateFormat::from_output_path(&output)
                .ok_or("output extension must be .zip, .7z, .tar.gz, .tgz, or .tar")?;
            let sources: Vec<PathBuf> = pos[1..].iter().map(PathBuf::from).collect();

            let report = create_archive(&sources, &output, format, level, |_| {})
                .map_err(|e| e.to_string())?;
            println!(
                "Created {} ({} files, {})",
                report.output_path.display(),
                report.files_added,
                format_bytes(report.archive_size)
            );
            Ok(())
        }
        other => Err(format!("unknown command: {other} (run with --help)")),
    }
}
