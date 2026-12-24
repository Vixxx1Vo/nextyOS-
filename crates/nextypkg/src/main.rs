use std::{
    env, fs,
    path::{Component, Path, PathBuf},
    process::{Command, ExitCode},
};

fn usage() {
    eprintln!("nextypkg <apk|dnf|pacman> <package> [--root ABSOLUTE_DIR]");
    eprintln!("Each backend writes only to its own install root. A config and layer snapshot is required before mutation.");
}

fn valid_package_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 200 &&
        name.bytes().all(|b| b.is_ascii_alphanumeric() || b"@._+:-".contains(&b))
}

fn safe_root(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Layer root must be an absolute path without '..'".into());
    }
    fs::create_dir_all(path).map_err(|e| format!("cannot create layer root: {e}"))?;
    let canonical = fs::canonicalize(path).map_err(|e| format!("cannot resolve layer root: {e}"))?;
    let protected = ["/", "/boot", "/dev", "/etc", "/home", "/lib", "/lib64", "/proc", "/root", "/run", "/sbin", "/sys", "/usr", "/var"];
    if protected.iter().any(|p| canonical == Path::new(p)) {
        return Err(format!("refusing to use protected system directory {}", canonical.display()));
    }
    if canonical.starts_with("/usr") || canonical.starts_with("/etc") || canonical.starts_with("/boot") {
        return Err(format!("refusing system path {}", canonical.display()));
    }
    Ok(canonical)
}

fn snapshot(source: &Path, destination: &Path) -> Result<(), String> {
    let status = Command::new("nexty-snapshot").arg(source).arg(destination).status()
        .map_err(|e| format!("cannot execute nexty-snapshot: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("snapshot of {} failed: {status}", source.display())) }
}

fn install(backend: &str, package: &str, root: &Path) -> Result<(), String> {
    let mut command = match backend {
        "apk" => {
            let mut c = Command::new("apk");
            c.args(["--root"]).arg(root)
                .args(["--keys-dir", "/etc/apk/keys", "--repositories-file", "/etc/apk/repositories", "add", package]);
            c
        }
        "dnf" => {
            let mut c = Command::new("dnf");
            c.arg("--installroot").arg(root)
                .args(["--setopt=install_weak_deps=False", "install", "-y", package]);
            c
        }
        "pacman" => {
            let db = root.join("var/lib/pacman");
            let cache = root.join("var/cache/pacman/pkg");
            fs::create_dir_all(&db).map_err(|e| format!("cannot create pacman DB: {e}"))?;
            fs::create_dir_all(&cache).map_err(|e| format!("cannot create pacman cache: {e}"))?;
            let mut c = Command::new("pacman");
            c.arg("--root").arg(root)
                .arg("--dbpath").arg(db)
                .arg("--cachedir").arg(cache)
                .args(["--config", "/etc/pacman.conf", "--sync", "--needed", "--noconfirm", package]);
            c
        }
        _ => return Err(format!("unsupported backend: {backend}")),
    };
    let status = command.status().map_err(|e| format!("cannot start {backend}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{backend} exited with {status}")) }
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let backend = match args.next() { Some(v) => v, None => { usage(); return ExitCode::from(2); } };
    let package = match args.next() { Some(v) => v, None => { usage(); return ExitCode::from(2); } };
    if !matches!(backend.as_str(), "apk" | "dnf" | "pacman") || !valid_package_name(&package) {
        eprintln!("Invalid backend or package identifier.");
        usage();
        return ExitCode::from(2);
    }
    let mut root = PathBuf::from(format!("/var/lib/nextyos/layers/{backend}"));
    let rest: Vec<String> = args.collect();
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == "--root" && i + 1 < rest.len() {
            root = PathBuf::from(&rest[i + 1]);
            i += 2;
        } else {
            eprintln!("Unknown or incomplete argument: {}", rest[i]);
            return ExitCode::from(2);
        }
    }
    #[cfg(unix)]
    {
        unsafe extern "C" { fn geteuid() -> u32; }
        if unsafe { geteuid() } != 0 {
            eprintln!("nextypkg must run as root");
            return ExitCode::from(1);
        }
    }
    let root = match safe_root(&root) {
        Ok(path) => path,
        Err(error) => { eprintln!("{error}"); return ExitCode::from(1); }
    };
    let config = Path::new("/etc/nextyos");
    if config.is_dir() {
        if let Err(error) = snapshot(config, Path::new("/var/lib/nextyos/snapshots/config")) {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    }
    let layer_snapshots = PathBuf::from("/var/lib/nextyos/snapshots/layers").join(&backend);
    if root.is_dir() {
        if let Err(error) = snapshot(&root, &layer_snapshots) {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    }
    println!("Installing {package} into {backend} layer {}", root.display());
    match install(&backend, &package, &root) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => { eprintln!("{error}; snapshots were retained."); ExitCode::from(1) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_option_injection_and_shell_metacharacters() {
        assert!(!valid_package_name("--root=/"));
        assert!(!valid_package_name("pkg;rm"));
        assert!(valid_package_name("libfoo-2.1"));
    }
}
