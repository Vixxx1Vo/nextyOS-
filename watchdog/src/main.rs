use std::{
    fs,
    fs::OpenOptions,
    io::{self, Write},
    os::fd::AsRawFd,
    path::Path,
    process::Command,
    collections::BTreeMap,
    thread,
    time::{Duration, SystemTime},
};

const WDIOC_SETTIMEOUT: u64 = 0xc004_5706;
const WDIOC_KEEPALIVE: u64 = 0x8004_5705;

unsafe extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

fn heartbeat_is_fresh(path: &Path, timeout: Duration) -> bool {
    fs::metadata(path).and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .map(|age| age < timeout)
        .unwrap_or(false)
}

fn set_timeout(fd: i32, seconds: &mut i32) -> io::Result<()> {
    let result = unsafe { ioctl(fd, WDIOC_SETTIMEOUT, seconds as *mut i32) };
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn keepalive(fd: i32) -> io::Result<()> {
    let result = unsafe { ioctl(fd, WDIOC_KEEPALIVE, core::ptr::null_mut::<i32>()) };
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn mark_success(grubenv: &str) -> io::Result<()> {
    const HEADER: &[u8] = b"# GRUB Environment Block\n";
    const BLOCK_SIZE: usize = 1024;
    let path = Path::new(grubenv);
    let current = fs::read(path)?;
    if current.len() != BLOCK_SIZE || !current.starts_with(HEADER) {
        return Err(io::Error::other("invalid GRUB environment block (expected 1024-byte grubenv)"));
    }

    let mut variables = BTreeMap::<String, String>::new();
    for raw in current.split(|byte| *byte == b'\n').skip(1) {
        if raw.is_empty() || raw.first() == Some(&b'#') { continue; }
        let line = std::str::from_utf8(raw)
            .map_err(|_| io::Error::other("GRUB environment contains non-UTF-8 data"))?;
        if let Some((key, value)) = line.split_once('=') {
            if !key.is_empty() { variables.insert(key.to_owned(), value.to_owned()); }
        }
    }
    variables.insert("boot_pending".into(), "0".into());
    variables.insert("boot_success".into(), "1".into());

    let mut updated = Vec::with_capacity(BLOCK_SIZE);
    updated.extend_from_slice(HEADER);
    for (key, value) in variables {
        if key.contains('=') || key.contains('\n') || value.contains('\n') {
            return Err(io::Error::other("invalid key/value in GRUB environment"));
        }
        updated.extend_from_slice(key.as_bytes());
        updated.push(b'=');
        updated.extend_from_slice(value.as_bytes());
        updated.push(b'\n');
    }
    if updated.len() > BLOCK_SIZE {
        return Err(io::Error::other("GRUB environment block is full"));
    }
    updated.resize(BLOCK_SIZE, b'#');

    // FAT/VFAT rename-over-existing is not reliable for this fixed GRUB block:
    // it can leave the old grubenv in place and create a second long-name entry.
    // Update the existing 1024-byte block in place and flush it before reporting success.
    let mut file = OpenOptions::new().write(true).open(path)?;
    file.write_all(&updated)?;
    file.sync_all()?;
    println!("Boot success recorded in writable ESP grubenv (boot_pending=0).");
    Ok(())
}

fn run_watchdog(device: &str, heartbeat: &str, timeout: u64) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).open(device)?;
    let fd = file.as_raw_fd();
    let mut configured = timeout as i32;
    set_timeout(fd, &mut configured)?;
    if configured < 4 { return Err(io::Error::other("watchdog timeout must be at least four seconds")); }
    println!("Watchdog {device} armed: timeout={configured}s heartbeat={heartbeat}");
    loop {
        if !heartbeat_is_fresh(Path::new(heartbeat), Duration::from_secs(12)) {
            eprintln!("PID 1 heartbeat expired; withholding WDIOC_KEEPALIVE so hardware resets the machine.");
            loop { thread::sleep(Duration::from_secs(60)); }
        }
        keepalive(fd)?;
        thread::sleep(Duration::from_secs((configured as u64 / 3).max(1)));
    }
}

fn self_test() -> io::Result<()> {
    let path = std::env::temp_dir().join(format!("nextyos-heartbeat-{}", std::process::id()));
    fs::write(&path, b"pid1\n")?;
    if !heartbeat_is_fresh(&path, Duration::from_secs(12)) {
        return Err(io::Error::other("fresh heartbeat rejected"));
    }
    thread::sleep(Duration::from_millis(30));
    if !heartbeat_is_fresh(&path, Duration::from_secs(12)) {
        return Err(io::Error::other("heartbeat freshness changed unexpectedly"));
    }
    fs::remove_file(path)?;
    println!("watchdog self-test: PASS (fresh heartbeat accepted)");
    Ok(())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "run".into());
    let result = match command.as_str() {
        "run" => {
            let device = args.next().unwrap_or_else(|| "/dev/watchdog".into());
            let heartbeat = args.next().unwrap_or_else(|| "/run/nextyos-init.heartbeat".into());
            let timeout = args.next().and_then(|v| v.parse().ok()).unwrap_or(30);
            run_watchdog(&device, &heartbeat, timeout)
        }
        "mark-success" => {
            let grubenv = args.next().unwrap_or_else(|| "/boot/efi/EFI/BOOT/grubenv".into());
            mark_success(&grubenv)
        }
        "self-test" => self_test(),
        _ => {
            eprintln!("Usage: nexty-watchdog [run [DEVICE [HEARTBEAT [TIMEOUT_SECONDS]]]|mark-success [GRUBENV]|self-test]");
            std::process::exit(2);
        }
    };
    if let Err(error) = result {
        let _ = writeln!(io::stderr(), "nexty-watchdog: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_recent_heartbeat() {
        let path = std::env::temp_dir().join(format!("nextyos-test-{}", std::process::id()));
        fs::write(&path, b"ok").unwrap();
        assert!(heartbeat_is_fresh(&path, Duration::from_secs(10)));
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn rejects_missing_heartbeat() {
        let path = std::env::temp_dir().join("nextyos-heartbeat-that-does-not-exist");
        let _ = fs::remove_file(&path);
        assert!(!heartbeat_is_fresh(&path, Duration::from_secs(10)));
    }
}

#[cfg(test)]
mod grubenv_tests {
    use super::*;
    #[test]
    fn mark_success_updates_grub_environment_block() {
        let path = std::env::temp_dir().join(format!("nextyos-grubenv-{}", std::process::id()));
        let mut data = b"# GRUB Environment Block\nboot_pending=1\ncustom=value\n".to_vec();
        data.resize(1024, b'#');
        fs::write(&path, data).unwrap();
        mark_success(path.to_str().unwrap()).unwrap();
        let result = fs::read_to_string(&path).unwrap();
        assert!(result.contains("boot_pending=0\n"));
        assert!(result.contains("boot_success=1\n"));
        assert!(result.contains("custom=value\n"));
        fs::remove_file(path).unwrap();
    }
}
