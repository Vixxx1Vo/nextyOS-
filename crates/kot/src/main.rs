const CAT: &str = r#"
       /\_/\\
  ____/ o o \\____
 /     .-^-.      \\
|     (  O  )      |
|      '---'       |
 \\________________/
"#;

fn main() {
    print!("{CAT}");
    println!("meow. nextyOS says hello.");
    if let Err(error) = std::process::Command::new("nexty-beep").arg("--meow").status() {
        eprintln!("PC speaker unavailable: {error}");
    }
}
