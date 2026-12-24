use std::{
    env, fs,
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn copy_tree(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for item in fs::read_dir(source)? {
        let item = item?;
        let src = item.path();
        let dst = destination.join(item.file_name());
        let kind = fs::symlink_metadata(&src)?.file_type();
        if kind.is_dir() {
            copy_tree(&src, &dst)?;
        } else if kind.is_file() {
            fs::copy(&src, &dst)?;
        } // Symlinks and special files are intentionally not followed.
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let source = PathBuf::from(args.get(1).map(String::as_str).unwrap_or("/etc/nextyos"));
    let root = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("/var/lib/nextyos/snapshots"));
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let destination = root.join(format!("config-{stamp}"));

    if !source.is_dir() {
        eprintln!("Snapshot source is not a directory: {}", source.display());
        std::process::exit(2);
    }
    if let Err(error) = copy_tree(&source, &destination) {
        eprintln!("Snapshot failed: {error}");
        let _ = fs::remove_dir_all(&destination);
        std::process::exit(1);
    }
    let manifest = format!(
        "format = 1\ncreated_unix = {stamp}\nsource = {:?}\nkind = \"configuration-only\"\n",
        source.display().to_string()
    );
    if let Err(error) = fs::write(destination.join("snapshot.toml"), manifest) {
        eprintln!("Cannot write snapshot manifest: {error}");
        std::process::exit(1);
    }
    println!("Configuration snapshot created: {}", destination.display());
}
