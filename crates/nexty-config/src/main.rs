use std::{env, fs, path::Path, process::{Command, ExitCode}};

fn usage(message: Option<&str>) {
    let catalog = nexty_i18n::system_catalog();
    if let Some(message) = message { eprintln!("{message}"); }
    println!("{}", catalog.get("config_usage").unwrap_or("nexty-config: language <en|zh|ru|de> | display list | display <OUTPUT> <MODE> | npu"));
}

fn set_language(lang: &str) -> ExitCode {
    if !["en", "zh", "ru", "de"].contains(&lang) {
        eprintln!("Unsupported language: {lang}");
        return ExitCode::from(2);
    }
    let path = Path::new("/etc/nextyos/language");
    if let Some(parent) = path.parent() {
        if let Err(e) = fs::create_dir_all(parent) {
            eprintln!("Cannot create config directory: {e}");
            return ExitCode::from(1);
        }
    }
    if let Err(e) = fs::write(path, format!("{lang}\n")) {
        eprintln!("Cannot write language setting: {e}");
        return ExitCode::from(1);
    }
    let catalog = nexty_i18n::system_catalog();
    println!("{}", catalog.get("language_set").unwrap_or("Language set to {lang}").replace("{lang}", lang));
    ExitCode::SUCCESS
}

fn display(args: &[String]) -> ExitCode {
    if args.len() == 1 && args[0] == "list" {
        return match Command::new("wlr-randr").output() {
            Ok(output) if output.status.success() => {
                print!("{}", String::from_utf8_lossy(&output.stdout));
                ExitCode::SUCCESS
            }
            Ok(output) => {
                eprint!("{}", String::from_utf8_lossy(&output.stderr));
                eprintln!("wlr-randr failed; ensure a Wayland compositor is running.");
                ExitCode::from(1)
            }
            Err(error) => { eprintln!("Cannot execute wlr-randr: {error}"); ExitCode::from(1) }
        };
    }
    if args.len() != 2 || !valid_output(&args[0]) || !valid_mode(&args[1]) {
        eprintln!("Usage: nexty-config display list | display <OUTPUT> <WIDTHxHEIGHT@HZ>");
        return ExitCode::from(2);
    }
    match Command::new("wlr-randr").args(["--output", &args[0], "--mode", &args[1]]).status() {
        Ok(status) if status.success() => {
            println!("Display mode applied: {} {}", args[0], args[1]);
            ExitCode::SUCCESS
        }
        Ok(status) => { eprintln!("wlr-randr exited with {status}"); ExitCode::from(1) }
        Err(error) => { eprintln!("Cannot execute wlr-randr: {error}"); ExitCode::from(1) }
    }
}

fn valid_output(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 &&
        value.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn valid_mode(value: &str) -> bool {
    let Some((resolution, refresh)) = value.split_once('@') else { return false; };
    let Some((width, height)) = resolution.split_once('x') else { return false; };
    width.parse::<u32>().is_ok_and(|v| v > 0) &&
        height.parse::<u32>().is_ok_and(|v| v > 0) &&
        refresh.trim_end_matches("Hz").parse::<f32>().is_ok_and(|v| v > 0.0 && v <= 1000.0)
}

fn npu() -> ExitCode {
    match fs::read_dir("/dev/accel") {
        Ok(entries) => {
            let devices: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            if devices.is_empty() { println!("No NPU accelerator nodes found."); }
            for device in devices { println!("NPU device: {}", device.display()); }
            ExitCode::SUCCESS
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            println!("{}", nexty_i18n::system_catalog().get("npu_unavailable").unwrap_or("NPU device is unavailable."));
            ExitCode::SUCCESS
        }
        Err(error) => { eprintln!("Cannot inspect /dev/accel: {error}"); ExitCode::from(1) }
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("language") if args.len() == 2 => set_language(&args[1]),
        Some("display") => display(&args[1..]),
        Some("npu") if args.len() == 1 => npu(),
        _ => { usage(None); ExitCode::from(2) }
    };
    std::process::exit(code.code().unwrap_or(1) as i32);
}
