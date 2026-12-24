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

fn run_smoke_test(name: &str, program: &str, args: &[&str], strict: bool) -> bool {
    println!("[TEST] Running {name} ...");
    match Command::new(program).args(args).status() {
        Ok(status) if status.success() => { println!("[TEST] {name}: PASS"); true }
        Ok(status) => {
            eprintln!("[TEST] {name}: FAIL ({status})");
            if strict { std::process::exit(1); }
            false
        }
        Err(error) => {
            eprintln!("[TEST] {name}: FAIL ({error})");
            if strict { std::process::exit(1); }
            false
        }
    }
}

fn has_cmdline_flag(flag: &str) -> bool {
    fs::read_to_string("/proc/cmdline")
        .map(|line| line.split_whitespace().any(|arg| arg == flag))
        .unwrap_or(false)
}

fn main() {
    println!("[BOOT] nextyOS init starting (PID 1)");
    for directory in ["/proc", "/sys", "/dev", "/run", "/boot", "/boot/efi"] {
        if let Err(error) = fs::create_dir_all(directory) {
            eprintln!("[ERROR] Cannot create {directory}: {error}");
        }
    }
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
        if let Ok(output) = Command::new("/bin/uname").arg("-r").output() {
            let release = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            let module_source = format!("/boot/efi/modules/{release}");
            let module_target = format!("/lib/modules/{release}");
            if std::path::Path::new(&module_source).is_dir() {
                let _ = fs::create_dir_all(&module_target);
                match Command::new("/bin/mount").args(["--bind", &module_source, &module_target]).status() {
                    Ok(status) if status.success() => println!("[BOOT] On-demand kernel modules mounted from ESP."),
                    Ok(status) => eprintln!("[BOOT] Kernel module bundle mount failed: {status}"),
                    Err(error) => eprintln!("[BOOT] Cannot mount kernel module bundle: {error}"),
                }
            }
        }
        if std::path::Path::new("/boot/efi/firmware").is_dir() {
            let _ = fs::create_dir_all("/lib/firmware");
            match Command::new("/bin/mount").args(["--bind", "/boot/efi/firmware", "/lib/firmware"]).status() {
                Ok(status) if status.success() => println!("[BOOT] Optional firmware bundle mounted from ESP."),
                Ok(status) => eprintln!("[BOOT] Firmware bundle mount failed: {status}"),
                Err(error) => eprintln!("[BOOT] Cannot mount firmware bundle: {error}"),
            }
        }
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
    let lowmem_test = has_cmdline_flag("nextyos.test_lowmem=1");
    let strict = lowmem_test || std::env::var_os("NEXTYOS_STRICT_SMOKE").is_some();
    let kot_ok = run_smoke_test("kot", "/bin/kot", &[], strict);
    let fetch_ok = run_smoke_test("nextyfetch", "/bin/nextyfetch", &[], strict);
    let _ = run_smoke_test("nextybeep", "/bin/nexty-beep", &["--demo"], strict);
    if lowmem_test && kot_ok && fetch_ok {
        let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        if let Some(line) = meminfo.lines().find(|line| line.starts_with("MemTotal:")) {
            println!("[LOWMEM] {line}");
        }
        println!("[LOWMEM] Linux terminal userspace PASS");
    }
    if fs::remove_file("/run/nextyos-boot.log").is_ok() { println!("[BOOT] Boot log cleanup: PASS"); }
    else { eprintln!("[BOOT] Boot log cleanup: FAIL"); }

    if has_cmdline_flag("nextyos.test_watchdog=1") {
        println!("[TEST] PID 1 heartbeat intentionally frozen; awaiting hardware watchdog reset.");
        loop { thread::sleep(Duration::from_secs(60)); }
    }

    loop {
        let _ = fs::write(heartbeat, format!("{}\n", std::process::id()));
        match Command::new("/bin/sh").spawn() {
            Ok(mut shell) => {
                println!("[INIT] Interactive terminal ready");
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
