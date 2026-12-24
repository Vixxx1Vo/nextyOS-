use std::{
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
        if io::stdin().read_line(&mut answer).is_err() {
            return true;
        }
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
            Ok(status) if status.success() => {
                println!("[BOOT] {name}: OK");
                return;
            }
            Ok(status) => eprintln!("[ERROR] {name} exited with {status}"),
            Err(error) => eprintln!("[ERROR] Failed to start {name}: {error}"),
        }
        if ask_skip(name) {
            return;
        }
    }
}

fn main() {
    println!("[BOOT] nextyOS init starting (PID 1)");
    boot_step("proc filesystem", &["-t", "proc", "proc", "/proc"]);
    boot_step("sysfs filesystem", &["-t", "sysfs", "sysfs", "/sys"]);
    boot_step("devtmpfs filesystem", &["-t", "devtmpfs", "devtmpfs", "/dev"]);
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
