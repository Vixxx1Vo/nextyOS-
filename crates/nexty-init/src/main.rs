use std::{io::{self, Write}, process::Command, thread, time::Duration};

fn ask_skip(name: &str) -> bool {
    print!("[ERROR] Skip failed step {name}? [Y/N] ");
    let _ = io::stdout().flush();
    let mut answer = String::new();
    io::stdin().read_line(&mut answer).is_ok() && answer.trim().eq_ignore_ascii_case("y")
}

fn boot_step(name: &str, program: &str, args: &[&str]) {
    println!("[BOOT] Starting {name} ...");
    match Command::new(program).args(args).status() {
        Ok(status) if status.success() => println!("[BOOT] {name}: OK"),
        Ok(status) => {
            eprintln!("[ERROR] {name} exited with {status}");
            if !ask_skip(name) { eprintln!("[BOOT] Continuing in degraded mode."); }
        }
        Err(error) => {
            eprintln!("[ERROR] Failed to start {name}: {error}");
            if !ask_skip(name) { eprintln!("[BOOT] Continuing in degraded mode."); }
        }
    }
}

fn main() {
    println!("[BOOT] nextyOS init starting (PID 1)");
    boot_step("proc filesystem", "mount", &["-t", "proc", "proc", "/proc"]);
    boot_step("sysfs filesystem", "mount", &["-t", "sysfs", "sysfs", "/sys"]);
    boot_step("devtmpfs filesystem", "mount", &["-t", "devtmpfs", "devtmpfs", "/dev"]);
    print!("\x1b[2J\x1b[H");
    println!("nextyOS userspace is starting.");
    loop {
        match Command::new("/bin/sh").status() {
            Ok(status) => eprintln!("[INIT] Shell exited ({status}); restarting in 1s."),
            Err(error) => eprintln!("[INIT] Cannot start /bin/sh: {error}; retrying in 5s."),
        }
        thread::sleep(Duration::from_secs(1));
    }
}
