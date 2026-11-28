use fontdue::{Font, FontSettings};
use std::{env, fs, path::PathBuf};
fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let font = fs::read(root.join("assets/IBMPlexSans.ttf")).expect("read bundled OFL font");
    let parsed = Font::from_bytes(font, FontSettings::default()).expect("parse bundled font");
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    for size in [15.0f32, 20.0, 28.0, 56.0] {
        let mut bytes = Vec::new();
        for ch in 32u8..=126 {
            let (metrics, bitmap) = parsed.rasterize(ch as char, size);
            bytes.extend_from_slice(&[
                ch,
                metrics.width as u8,
                metrics.height as u8,
                metrics.xmin as i8 as u8,
                metrics.ymin as i8 as u8,
            ]);
            bytes.extend_from_slice(&(metrics.advance_width as u16).to_le_bytes());
            bytes.extend_from_slice(&bitmap);
        }
        fs::write(out.join(format!("atlas-{}.bin", size as u32)), bytes).expect("write font atlas");
    }
    println!("cargo:rerun-if-changed=assets/IBMPlexSans.ttf");
}
