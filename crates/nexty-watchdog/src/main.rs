use std::{fs::OpenOptions, io::Write, thread, time::Duration};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "/dev/watchdog".into());
    let mut watchdog = match OpenOptions::new().write(true).open(&path) {
        Ok(file) => file,
        Err(error) => { eprintln!("Cannot open {path}: {error}"); std::process::exit(1); }
    };
    println!("Hardware watchdog armed at {path}; pet interval 5 seconds.");
    loop {
        if let Err(error) = watchdog.write_all(&[0]) {
            eprintln!("Watchdog keepalive failed: {error}");
            std::process::exit(1);
        }
        thread::sleep(Duration::from_secs(5));
    }
}
