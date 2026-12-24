use std::{fs, fs::OpenOptions, io::Write, thread, time::{Duration, SystemTime}};

fn main() {
    let mut args = std::env::args().skip(1);
    let device = args.next().unwrap_or_else(|| "/dev/watchdog".into());
    let heartbeat = args.next().unwrap_or_else(|| "/run/nextyos-init.heartbeat".into());
    let mut watchdog = match OpenOptions::new().write(true).open(&device) {
        Ok(file) => file,
        Err(error) => { eprintln!("Cannot open {device}: {error}"); std::process::exit(1); }
    };
    println!("Hardware watchdog armed at {device}; supervising PID 1 heartbeat.");
    loop {
        let fresh = fs::metadata(&heartbeat).and_then(|m| m.modified())
            .ok().and_then(|t| SystemTime::now().duration_since(t).ok())
            .map(|age| age < Duration::from_secs(12)).unwrap_or(false);
        if !fresh {
            eprintln!("PID 1 heartbeat expired; stop feeding hardware watchdog.");
            // Keep the file descriptor open. CONFIG_WATCHDOG_NOWAYOUT must be enabled
            // so the device cannot be disarmed by closing it.
            loop { thread::sleep(Duration::from_secs(60)); }
        }
        if let Err(error) = watchdog.write_all(&[0]) {
            eprintln!("Watchdog keepalive failed: {error}");
            std::process::exit(1);
        }
        thread::sleep(Duration::from_secs(5));
    }
}
