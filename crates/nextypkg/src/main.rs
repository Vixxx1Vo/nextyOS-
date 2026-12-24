use std::{env, fs, path::Path, process::{Command, ExitCode}};

fn usage() {
    eprintln!("nextypkg <apk|dnf|pacman> <package> [--root DIR]");
    eprintln!("Each backend targets a separate root; run as root. A config snapshot is taken before mutation.");
}
fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let backend = match args.next() { Some(v) => v, None => { usage(); return ExitCode::from(2); } };
    let package = match args.next() { Some(v) if !v.starts_with('-') => v, _ => { usage(); return ExitCode::from(2); } };
    let rest: Vec<String> = args.collect();
    let mut root = format!("/var/lib/nextyos/layers/{backend}");
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == "--root" && i + 1 < rest.len() { root = rest[i+1].clone(); i += 2; }
        else { eprintln!("Unknown argument: {}", rest[i]); return ExitCode::from(2); }
    }
    if !matches!(backend.as_str(), "apk" | "dnf" | "pacman") { usage(); return ExitCode::from(2); }
    let root_path = Path::new(&root);
    if !root_path.is_absolute() || root_path.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        eprintln!("Layer root must be an absolute path without parent traversal.");
        return ExitCode::from(2);
    }
    if unsafe { libc_geteuid() } != 0 { eprintln!("nextypkg must run as root"); return ExitCode::from(1); }

    if let Err(error) = fs::create_dir_all(&root) { eprintln!("Cannot create layer root {root}: {error}"); return ExitCode::from(1); }
    for (source, destination) in [
        ("/etc/nextyos", "/var/lib/nextyos/snapshots/config"),
        (root.as_str(), "/var/lib/nextyos/snapshots/package-layers"),
    ] {
        if !Path::new(source).is_dir() { continue; }
        let snapshot = Command::new("nexty-snapshot").arg(source).arg(destination).status();
        match snapshot {
            Ok(s) if s.success() => {},
            Ok(s) => { eprintln!("Snapshot failed: {s}"); return ExitCode::from(1); },
            Err(e) => { eprintln!("Cannot run nexty-snapshot: {e}"); return ExitCode::from(1); }
        }
    }

    let (program, mut command) = match backend.as_str() {
        "apk" => { let mut c = Command::new("apk"); c.args(["--root", &root, "add", &package]); ("apk", c) },
        "dnf" => { let mut c = Command::new("dnf"); c.args(["--installroot", &root, "--releasever", "stable", "install", "-y", &package]); ("dnf", c) },
        "pacman" => { let mut c = Command::new("pacman"); c.args(["--root", &root, "--sync", "--needed", "--noconfirm", &package]); ("pacman", c) },
        _ => unreachable!(),
    };
    println!("Installing {package} into isolated {backend} root {root}");
    match command.status() {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        Ok(s) => { eprintln!("{program} failed: {s}; configuration snapshot retained."); ExitCode::from(1) },
        Err(e) => { eprintln!("Cannot execute {program}: {e}"); ExitCode::from(1) }
    }
}

#[cfg(unix)]
unsafe fn libc_geteuid() -> u32 {
    unsafe extern "C" { fn geteuid() -> u32; }
    // SAFETY: geteuid has no preconditions and returns the effective uid.
    unsafe { geteuid() }
}
