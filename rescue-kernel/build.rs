fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .expect("Cargo always provides CARGO_MANIFEST_DIR to build scripts");
    println!("cargo:rustc-link-arg-bin=rescue-kernel=-T{manifest_dir}/linker.ld");
    println!("cargo:rerun-if-changed=linker.ld");
}
