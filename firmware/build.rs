use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let kind = match std::env::var("CARGO_FEATURE_RAM") {
        Ok(_) => "ram",
        Err(_) => "flash",
    };
    for part in ["memory", "fast"] {
        std::fs::copy(
            dir.join(format!("{part}-{kind}.x")),
            out.join(format!("{part}.x")),
        )
        .unwrap();
    }
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg=-T{}/link.x", dir.display());
    println!("cargo:rustc-link-arg=--nmagic");
    for file in [
        "link.x",
        "memory-flash.x",
        "memory-ram.x",
        "fast-flash.x",
        "fast-ram.x",
        "build.rs",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
}
