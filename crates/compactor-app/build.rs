//! Deflates the Material icons into one blob, a third of their 680 KB. Inflated it reads: the icon
//! count as a little-endian `u32`, the end of each icon's SVG as a `u32` each, then the SVGs.

use std::path::Path;
use std::{env, fs};

fn main() {
    let icons = Path::new("assets/material-icons");
    println!("cargo::rerun-if-changed={}", icons.display());
    let svgs: Vec<Vec<u8>> = (0..)
        .map(|index| icons.join(format!("{index}.svg")))
        .take_while(|path| path.exists())
        .map(|path| fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .collect();
    let mut blob = Vec::new();
    blob.extend_from_slice(&u32::try_from(svgs.len()).expect("few icons").to_le_bytes());
    let mut end = 0u32;
    for svg in &svgs {
        end += u32::try_from(svg.len()).expect("small icons");
        blob.extend_from_slice(&end.to_le_bytes());
    }
    blob.extend(svgs.concat());
    let out = Path::new(&env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"))
        .join("material-icons.deflate");
    fs::write(out, miniz_oxide::deflate::compress_to_vec(&blob, 10)).expect("OUT_DIR is writable");
}
