use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const EMPTY_ZIP: &[u8] = &[
    0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

fn main() {
    println!("cargo:rerun-if-changed=../../assets/openrar.ico");
    println!("cargo:rerun-if-changed=../../assets/openrar.rc");
    println!("cargo:rerun-if-changed=payload.zip");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    let real_payload = manifest_dir.join("payload.zip");
    let payload_path = if real_payload.is_file() {
        real_payload
    } else {
        let fallback = out_dir.join("empty_payload.zip");
        fs::write(&fallback, EMPTY_ZIP).expect("write fallback empty payload.zip");
        fallback
    };
    println!("cargo:rustc-env=OPENRAR_PAYLOAD_ZIP={}", payload_path.display());

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let res_path = out_dir.join("openrar_setup.res");

    if let Some(rc) = find_rc_exe() {
        let status = Command::new(rc)
            .args([
                "/nologo",
                "/fo",
                &res_path.display().to_string(),
                "../../assets/openrar.rc",
            ])
            .status();
        if let Ok(st) = status {
            if st.success() {
                println!("cargo:rustc-link-arg-bin=openrar-setup={}", res_path.display());
            }
        }
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = std::fs::read_dir(kits).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path().join("x64").join("rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    versions.sort();
    versions.pop()
}