use std::{
    env, fs, io,
    path::{Component, Path, PathBuf},
    process::{Command, ExitCode},
    time::{SystemTime, UNIX_EPOCH},
};

fn usage() {
    eprintln!("nextypkg <apk|dnf|pacman> <package> [--root ABSOLUTE_DIR]");
    eprintln!("Installs into a transactional overlay layer; failed transactions are unmounted and discarded.");
}

fn valid_package_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._+:-".contains(&b))
}

fn safe_root(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Layer root must be an absolute path without '..'".into());
    }
    let raw = path.to_string_lossy();
    if raw.contains(':') || raw.contains(',') || raw.contains('\\') {
        return Err("Layer root cannot contain ':', ',' or '\\' (overlayfs mount-option delimiters)".into());
    }
    fs::create_dir_all(path).map_err(|e| format!("cannot create layer root: {e}"))?;
    let canonical = fs::canonicalize(path).map_err(|e| format!("cannot resolve layer root: {e}"))?;
    let protected = [
        "/", "/boot", "/dev", "/etc", "/home", "/lib", "/lib64", "/proc", "/root",
        "/run", "/sbin", "/sys", "/usr", "/var/lib/nextyos/transactions",
        "/var/lib/nextyos/overlay-layers",
    ];
    if protected.iter().any(|p| canonical == Path::new(p)) {
        return Err(format!("refusing to use protected system directory {}", canonical.display()));
    }
    if ["/usr", "/etc", "/boot", "/var/lib/nextyos/transactions", "/var/lib/nextyos/overlay-layers"]
        .iter().any(|p| canonical.starts_with(p))
    {
        return Err(format!("refusing system/state path {}", canonical.display()));
    }
    Ok(canonical)
}

fn snapshot(source: &Path, destination: &Path) -> Result<(), String> {
    let status = Command::new("nexty-snapshot")
        .arg(source)
        .arg(destination)
        .status()
        .map_err(|e| format!("cannot execute nexty-snapshot: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("snapshot of {} failed: {status}", source.display()))
    }
}

fn committed_layers(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut layers = Vec::new();
    if !root.exists() {
        return Ok(layers);
    }
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            layers.push(entry.path());
        }
    }
    layers.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    Ok(layers)
}

struct MountStack {
    targets: Vec<PathBuf>,
}

impl MountStack {
    fn new() -> Self {
        Self { targets: Vec::new() }
    }

    fn overlay(
        &mut self,
        lowerdirs: &[PathBuf],
        upper: &Path,
        work: &Path,
        merged: &Path,
    ) -> Result<(), String> {
        let lower = lowerdirs
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(":");
        let options = format!(
            "lowerdir={lower},upperdir={},workdir={}",
            upper.display(),
            work.display()
        );
        let status = Command::new("mount")
            .args(["-t", "overlay", "overlay", "-o"])
            .arg(&options)
            .arg(merged)
            .status()
            .map_err(|e| format!("cannot execute overlayfs mount: {e}"))?;
        if !status.success() {
            return Err(format!("overlayfs mount failed: {status}"));
        }
        self.targets.push(merged.to_path_buf());
        Ok(())
    }

    fn bind(&mut self, source: &str, target: &Path) -> Result<(), String> {
        let status = Command::new("mount")
            .args(["--bind", source])
            .arg(target)
            .status()
            .map_err(|e| format!("cannot bind-mount {source}: {e}"))?;
        if !status.success() {
            return Err(format!("bind mount {source} -> {} failed: {status}", target.display()));
        }
        self.targets.push(target.to_path_buf());
        Ok(())
    }

    fn unmount_all(&mut self) -> Result<(), String> {
        let mut errors = Vec::new();
        while let Some(target) = self.targets.last().cloned() {
            match Command::new("umount").arg(&target).status() {
                Ok(status) if status.success() => { self.targets.pop(); }
                Ok(status) => {
                    errors.push(format!("umount {} failed: {status}", target.display()));
                    break;
                }
                Err(error) => {
                    errors.push(format!("cannot umount {}: {error}", target.display()));
                    break;
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

impl Drop for MountStack {
    fn drop(&mut self) {
        let _ = self.unmount_all();
    }
}

fn backend_command(backend: &str, package: &str) -> Result<(&'static str, Vec<String>), String> {
    let (program, args): (&str, &[&str]) = match backend {
        "apk" => ("/sbin/apk", &["add", "--no-cache"]),
        "dnf" => ("/usr/bin/dnf", &["install", "-y"]),
        "pacman" => ("/usr/bin/pacman", &["-S", "--needed", "--noconfirm"]),
        _ => return Err(format!("unsupported backend: {backend}")),
    };
    let mut owned = args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    owned.push(package.to_owned());
    Ok((program, owned))
}

fn validate_backend_root(root: &Path, backend: &str) -> Result<(), String> {
    let (program, _) = backend_command(backend, "validation-probe")?;
    let relative = program.strip_prefix("/").unwrap_or(program);
    let executable = root.join(relative);
    let metadata = fs::metadata(&executable).map_err(|error| {
        format!("package manager {program} is missing from target root {}: {error}", root.display())
    })?;
    if !metadata.is_file() {
        return Err(format!("package manager path is not a regular file: {}", executable.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(format!("package manager is not executable in target root: {}", executable.display()));
        }
    }
    Ok(())
}

fn rollback_transaction<T>(transaction: &Path, cause: String) -> Result<T, String> {
    match fs::remove_dir_all(transaction) {
        Ok(()) => Err(format!("{cause}; transaction rolled back and upperdir discarded")),
        Err(_cleanup) if !transaction.exists() => {
            Err(format!("{cause}; transaction directory was already removed"))
        }
        Err(cleanup) => Err(format!(
            "{cause}; rollback cleanup failed ({cleanup}); transaction retained at {} for recovery",
            transaction.display()
        )),
    }
}

fn install_transaction(backend: &str, package: &str, base: &Path) -> Result<PathBuf, String> {
    // Fail before creating mounts or a transaction if the target root cannot run its own package manager.
    validate_backend_root(base, backend)?;
    let state = Path::new("/var/lib/nextyos");
    let committed_root = state.join("overlay-layers").join(backend);
    let transactions = state.join("transactions");
    fs::create_dir_all(&committed_root).map_err(|e| format!("cannot create committed layer root: {e}"))?;
    fs::create_dir_all(&transactions).map_err(|e| format!("cannot create transaction root: {e}"))?;

    let layers = committed_layers(&committed_root)
        .map_err(|e| format!("cannot enumerate committed layers: {e}"))?;
    if layers.len() >= 48 {
        return Err("overlay layer limit reached (48); compact committed layers before installing".into());
    }

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let id = format!("layer-{stamp:032x}-{}", std::process::id());
    let transaction = transactions.join(format!("{backend}-{id}"));
    let upper = transaction.join("upper");
    let work = transaction.join("work");
    let merged = transaction.join("merged");
    fs::create_dir_all(&upper).map_err(|e| format!("cannot create upperdir: {e}"))?;
    fs::create_dir_all(&work).map_err(|e| format!("cannot create workdir: {e}"))?;
    fs::create_dir_all(&merged).map_err(|e| format!("cannot create merged view: {e}"))?;

    let mut lowerdirs = layers;
    lowerdirs.push(base.to_path_buf());
    let result = (|| {
        let mut mounts = MountStack::new();
        mounts.overlay(&lowerdirs, &upper, &work, &merged)?;
        for dir in ["proc", "sys", "dev"] {
            fs::create_dir_all(merged.join(dir))
                .map_err(|e| format!("cannot create chroot /{dir}: {e}"))?;
        }
        mounts.bind("/proc", &merged.join("proc"))?;
        mounts.bind("/sys", &merged.join("sys"))?;
        mounts.bind("/dev", &merged.join("dev"))?;

        let (program, args) = backend_command(backend, package)?;
        let status = Command::new("chroot")
            .arg(&merged)
            .arg(program)
            .args(&args)
            .status()
            .map_err(|e| format!("cannot execute package manager in chroot: {e}"))?;
        if !status.success() {
            return Err(format!("{backend} chroot install exited with {status}"));
        }

        mounts.unmount_all()?;
        Ok(())
    })();

    if let Err(error) = result {
        return rollback_transaction(&transaction, error);
    }

    let committed = committed_root.join(&id);
    fs::rename(&upper, &committed)
        .map_err(|e| format!("cannot commit overlay layer {}: {e}", committed.display()))?;
    let manifest = format!(
        "format = 2\nbackend = \"{backend}\"\npackage = \"{package}\"\ncreated_unix_ns = {stamp}\nbase = {:?}\nwhiteout_format = \"overlayfs-native\"\ncommit_method = \"same-filesystem-rename-preserves-xattrs\"\n",
        base.display().to_string()
    );
    fs::write(committed_root.join(format!("{id}.toml")), manifest)
        .map_err(|e| format!("layer committed but manifest write failed: {e}"))?;
    fs::remove_dir_all(&transaction)
        .map_err(|e| format!("layer committed but transaction cleanup failed: {e}"))?;
    Ok(committed)
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let backend = match args.next() {
        Some(v) => v,
        None => {
            usage();
            return ExitCode::from(2);
        }
    };
    let package = match args.next() {
        Some(v) => v,
        None => {
            usage();
            return ExitCode::from(2);
        }
    };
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
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        if unsafe { geteuid() } != 0 {
            eprintln!("nextypkg must run as root");
            return ExitCode::from(1);
        }
    }

    let base = match safe_root(&root) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };

    let config = Path::new("/etc/nextyos");
    if config.is_dir() {
        if let Err(error) = snapshot(config, Path::new("/var/lib/nextyos/snapshots/config")) {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    }

    println!("Installing {package} through {backend} in a transactional overlayfs chroot.");
    match install_transaction(&backend, &package, &base) {
        Ok(layer) => {
            println!("Transaction committed as overlay layer: {}", layer.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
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

    #[test]
    fn rejects_missing_package_manager_before_chroot() {
        let root = env::temp_dir().join(format!("nextypkg-root-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        assert!(validate_backend_root(&root, "apk").unwrap_err().contains("missing from target root"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_transaction_removes_its_uncommitted_upperdir() {
        let root = env::temp_dir().join(format!("nextypkg-rollback-{}", std::process::id()));
        fs::create_dir_all(root.join("upper")).unwrap();
        fs::write(root.join("upper/partial-package-file"), b"partial").unwrap();
        let result: Result<(), String> = rollback_transaction(&root, "simulated package manager failure".into());
        assert!(result.unwrap_err().contains("rolled back"));
        assert!(!root.exists());
    }

    #[test]
    fn committed_layers_are_ordered_newest_first() {
        let root = env::temp_dir().join(format!("nextypkg-layers-{}", std::process::id()));
        fs::create_dir_all(root.join("layer-a")).unwrap();
        fs::create_dir_all(root.join("layer-c")).unwrap();
        fs::create_dir_all(root.join("layer-b")).unwrap();
        let layers = committed_layers(&root).unwrap();
        let names = layers.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect::<Vec<_>>();
        assert_eq!(names, vec!["layer-c".to_owned(), "layer-b".to_owned(), "layer-a".to_owned()]);
        fs::remove_dir_all(root).unwrap();
    }
}
