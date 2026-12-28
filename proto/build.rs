//! Puts all fonts into one block, with a mark and a sum of them in front, for
//! `src/ui/faces.rs`.

use std::fmt::Write as _;
use std::path::PathBuf;

/// In the order of `Face`.
const FONTS: [&str; 11] = [
    "14b", "17m", "18b", "19s", "22s", "26b", "31b", "41b", "52b", "148b", "icons",
];

fn main() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("src/ui/fonts");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut body = Vec::new();
    let mut lengths = String::new();
    for name in FONTS {
        let path = dir.join(format!("{name}.font"));
        println!("cargo:rerun-if-changed={}", path.display());
        let font = std::fs::read(path).unwrap();
        write!(lengths, "{}, ", font.len()).unwrap();
        body.extend(font);
    }
    // FNV-1a.
    let sum = body.iter().fold(0x811C_9DC5_u32, |sum, byte| {
        (sum ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    });
    let mut block = b"SHKF".to_vec();
    block.extend(sum.to_le_bytes());
    block.extend(&body);
    let made = format!(
        "const LENGTHS: [usize; {}] = [{lengths}];\nconst SUM: u32 = {sum};\nconst SIZE: usize = {};\n",
        FONTS.len(),
        block.len()
    );
    std::fs::write(out.join("fonts.bin"), block).unwrap();
    std::fs::write(out.join("fonts.rs"), made).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}
