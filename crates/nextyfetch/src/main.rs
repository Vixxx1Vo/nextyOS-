use std::{fs, path::Path};

const CAT: &str = r#"
 /\_/\\
( o.o )
 > ^ <
"#;

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|_| "unknown".into()).trim().to_owned()
}

fn main() {
    let catalog = nexty_i18n::system_catalog();
    let pretty = fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("PRETTY_NAME=")).map(str::to_owned))
        .unwrap_or_else(|| "nextyOS (development)".into());
    let kernel = read("/proc/sys/kernel/osrelease");
    let mem = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let total = mem.lines().find(|l| l.starts_with("MemTotal:")).unwrap_or("MemTotal: unknown");
    let accel = Path::new("/dev/accel").read_dir().map(|d| d.count().to_string()).unwrap_or_else(|_| "0".into());
    println!("\x1b[1;36m{CAT}\x1b[0m");
    println!("  {pretty}");
    println!("  Kernel: {kernel}");
    println!("  Memory: {total}");
    println!("  NPU devices: {accel}");
    println!("  Display policy: event-driven (compositor integration pending)");
    println!("  Language: {}", catalog.language());
    if let Some(message) = catalog.get("boot_ready") { println!("  {message}"); }
    println!("  Architecture: {}", std::env::consts::ARCH);
}
