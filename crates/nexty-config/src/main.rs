use std::{env, fs, path::Path};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() == 3 && args[1] == "language" {
        let lang = &args[2];
        if !["en", "zh", "ru", "de"].contains(&lang.as_str()) {
            eprintln!("Unsupported language: {lang}");
            std::process::exit(2);
        }
        let path = Path::new("/etc/nextyos/language");
        if let Some(parent) = path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                eprintln!("Cannot create config directory: {e}");
                std::process::exit(1);
            }
        }
        if let Err(e) = fs::write(path, format!("{lang}\n")) {
            eprintln!("Cannot write language setting: {e}");
            std::process::exit(1);
        }
        println!("Language set to {lang}");
        return;
    }
    println!("nexty-config: language <en|zh|ru|de>");
    println!("Display refresh policy and NPU settings are not implemented yet.");
}
