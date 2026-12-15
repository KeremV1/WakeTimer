use std::{env, fs, path::PathBuf, process::Command};

fn find_rc() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = fs::read_dir(&kits)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    versions.reverse();
    for dir in versions {
        let candidate = dir.join("x64").join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=WakeTimer.rc");
    println!("cargo:rerun-if-changed=WakeTimer.ico");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_file = manifest_dir.join("WakeTimer.rc");
    let res_file = out_dir.join("WakeTimer.res");

    if let Some(rc) = find_rc() {
        let status = Command::new(rc)
            .args(["/nologo", "/fo"])
            .arg(&res_file)
            .arg(&rc_file)
            .current_dir(&manifest_dir)
            .status()
            .expect("Failed to execute rc.exe");
        assert!(status.success(), "rc.exe failed to compile WakeTimer.rc");
        println!("cargo:rustc-link-arg-bins={}", res_file.display());
    }
}
