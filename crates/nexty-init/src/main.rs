use std::{
    fs,
    io::{self, IsTerminal, Write},
    process::Command,
    thread,
    time::Duration,
};

fn ask_skip(name: &str) -> bool {
    if !io::stdin().is_terminal() {
        eprintln!("[BOOT] No interactive console; continuing without {name}.");
        return true;
    }
    loop {
        print!("[ERROR] Skip failed step {name}? [Y/N] ");
        let _ = io::stdout().flush();
        let mut answer = String::new();
        if io::stdin().read_line(&mut answer).is_err() { return true; }
        match answer.trim().to_ascii_lowercase().as_str() {
            "y" | "yes" => return true,
            "n" | "no" => return false,
            _ => println!("[BOOT] Please answer Y or N."),
        }
    }
}

fn boot_step(name: &str, args: &[&str]) {
    loop {
        println!("[BOOT] Starting {name} ...");
        match Command::new("/bin/mount").args(args).status() {
            Ok(status) if status.success() => { println!("[BOOT] {name}: OK"); return; }
            Ok(status) => eprintln!("[ERROR] {name} exited with {status}"),
            Err(error) => eprintln!("[ERROR] Failed to start {name}: {error}"),
        }
        if ask_skip(name) { return; }
    }
}

fn run_smoke_test(name: &str, program: &str, args: &[&str]) {
    println!("[TEST] Running {name} ...");
    match Command::new(program).args(args).status() {
        Ok(status) if status.success() => println!("[TEST] {name}: PASS"),
        Ok(status) => { eprintln!("[TEST] {name}: FAIL ({status})"); if std::env::var_os("NEXTYOS_STRICT_SMOKE").is_some() { std::process::exit(1); } }
        Err(error) => { eprintln!("[TEST] {name}: FAIL ({error})"); if std::env::var_os("NEXTYOS_STRICT_SMOKE").is_some() { std::process::exit(1); } }
    }
}

fn main() {
    println!("[BOOT] nextyOS init starting (PID 1)");
    let _ = fs::write("/run/nextyos-boot.log", "[BOOT] nextyOS boot log\n");
    boot_step("proc filesystem", &["-t", "proc", "proc", "/proc"]);
    boot_step("sysfs filesystem", &["-t", "sysfs", "sysfs", "/sys"]);
    boot_step("devtmpfs filesystem", &["-t", "devtmpfs", "devtmpfs", "/dev"]);
    let _ = fs::create_dir_all("/run");
    let _ = fs::create_dir_all("/boot/efi");
    let esp_mounted = ["/dev/sda1", "/dev/vda1", "/dev/nvme0n1p1"].iter().any(|device| {
        Command::new("/bin/mount").args(["-t", "vfat", device, "/boot/efi"]).status()
            .map(|s| s.success()).unwrap_or(false)
    });
    if esp_mounted {
        println!("[BOOT] Writable EFI System Partition mounted at /boot/efi.");
    } else {
        eprintln!("[ERROR] Writable ESP not found; boot success will not be recorded.");
    }

    let heartbeat = "/run/nextyos-init.heartbeat";
    let _ = fs::write(heartbeat, format!("{}\n", std::process::id()));
    if std::path::Path::new("/dev/watchdog").exists() {
        match Command::new("/bin/nexty-watchdog")
            .arg("run").arg("/dev/watchdog").arg(heartbeat).arg("30").spawn() {
            Ok(_) => println!("[BOOT] Hardware watchdog service started."),
            Err(error) => eprintln!("[ERROR] Watchdog service unavailable: {error}"),
        }
    }

    print!("\x1b[2J\x1b[H");
    let catalog = nexty_i18n::system_catalog();
    println!("{}", catalog.get("boot_ready").unwrap_or("System is ready."));
    run_smoke_test("kot", "/bin/kot", &[]);
    run_smoke_test("nextyfetch", "/bin/nextyfetch", &[]);
    run_smoke_test("nextybeep", "/bin/nexty-beep", &["--demo"]);
    if fs::remove_file("/run/nextyos-boot.log").is_ok() { println!("[BOOT] Boot log cleanup: PASS"); }
    else { eprintln!("[BOOT] Boot log cleanup: FAIL"); }

    let watchdog_test = fs::read_to_string("/proc/cmdline")
        .map(|line| line.split_whitespace().any(|arg| arg == "nextyos.test_watchdog=1"))
        .unwrap_or(false);
    if watchdog_test {
        println!("[TEST] PID 1 heartbeat intentionally frozen; awaiting hardware watchdog reset.");
        loop { thread::sleep(Duration::from_secs(60)); }
    }

    loop {
        let _ = fs::write(heartbeat, format!("{}\n", std::process::id()));
        match Command::new("/bin/sh").spawn() {
            Ok(mut shell) => {
                let _ = Command::new("/bin/nexty-watchdog").arg("mark-success").arg("/boot/efi/EFI/BOOT/grubenv").status();
                loop {
                let _ = fs::write(heartbeat, format!("{}\n", std::process::id()));
                match shell.try_wait() {
                    Ok(Some(status)) => { eprintln!("[INIT] Shell exited ({status}); restarting."); break; }
                    Ok(None) => thread::sleep(Duration::from_secs(2)),
                    Err(error) => { eprintln!("[INIT] Failed to wait for shell: {error}"); break; }
                }
                }
            },
            Err(error) => eprintln!("[INIT] Cannot start /bin/sh: {error}"),
        }
        thread::sleep(Duration::from_secs(1));
    }
}
