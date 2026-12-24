use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(unix)]
fn copy_node(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let metadata = fs::symlink_metadata(source)?;
    let kind = metadata.file_type();
    if kind.is_symlink() {
        let target = fs::read_link(source)?;
        if let Some(parent) = destination.parent() { fs::create_dir_all(parent)?; }
        symlink(target, destination)?;
    } else if kind.is_dir() {
        fs::create_dir_all(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_node(&entry.path(), &destination.join(entry.file_name()))?;
        }
        fs::set_permissions(destination, fs::Permissions::from_mode(metadata.permissions().mode()))?;
    } else if kind.is_file() {
        if let Some(parent) = destination.parent() { fs::create_dir_all(parent)?; }
        fs::copy(source, destination)?;
        fs::set_permissions(destination, fs::Permissions::from_mode(metadata.permissions().mode()))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn copy_node(source: &Path, destination: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() { return Err(io::Error::other("symlink snapshots require Unix")); }
    if metadata.is_dir() {
        fs::create_dir_all(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_node(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else if metadata.is_file() {
        if let Some(parent) = destination.parent() { fs::create_dir_all(parent)?; }
        fs::copy(source, destination)?;
    }
    Ok(())
}

fn main() {
    let mut args = env::args().skip(1);
    let source = PathBuf::from(args.next().unwrap_or_else(|| "/etc/nextyos".into()));
    let snapshot_root = PathBuf::from(args.next().unwrap_or_else(|| "/var/lib/nextyos/snapshots".into()));
    if args.next().is_some() {
        eprintln!("Usage: nexty-snapshot [SOURCE_DIRECTORY [SNAPSHOT_ROOT]]");
        std::process::exit(2);
    }
    if !source.is_absolute() || !snapshot_root.is_absolute() || !source.is_dir() {
        eprintln!("Snapshot source and destination must be absolute; source must exist.");
        std::process::exit(2);
    }
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let destination = snapshot_root.join(format!("snapshot-{stamp}"));
    if let Err(error) = fs::create_dir_all(&snapshot_root).and_then(|_| copy_node(&source, &destination)) {
        eprintln!("Snapshot failed: {error}");
        let _ = fs::remove_dir_all(&destination);
        std::process::exit(1);
    }
    let manifest = format!(
        "format = 2\ncreated_unix_ns = {stamp}\nsource = {:?}\nkind = \"filesystem-tree\"\n",
        source.display().to_string()
    );
    if let Err(error) = fs::write(destination.join("snapshot.toml"), manifest) {
        eprintln!("Cannot write snapshot manifest: {error}");
        let _ = fs::remove_dir_all(&destination);
        std::process::exit(1);
    }
    println!("Snapshot created: {}", destination.display());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copies_regular_files_and_directories() {
        let base = env::temp_dir().join(format!("nexty-snapshot-test-{}", std::process::id()));
        let src = base.join("src");
        let dst = base.join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("state"), b"durable").unwrap();
        copy_node(&src, &dst).unwrap();
        assert_eq!(fs::read(dst.join("state")).unwrap(), b"durable");
        fs::remove_dir_all(base).unwrap();
    }
}
