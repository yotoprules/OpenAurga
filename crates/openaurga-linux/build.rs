//! Compiles the C parts and links the FFmpeg that tools/linux/ffmpeg.sh builds.

#[cfg(target_os = "linux")]
use std::path::PathBuf;

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let ffmpeg = root.join("../../target/linux/ffmpeg");
    println!("cargo:rerun-if-changed={}", ffmpeg.join("lib/libavcodec.a").display());
    if !ffmpeg.join("lib/libavcodec.a").exists() {
        panic!("FFmpeg is missing. Run tools/linux/headers.sh and tools/linux/ffmpeg.sh first.");
    }
    for f in ["src/decoder.c", "src/secret.c"] {
        println!("cargo:rerun-if-changed={f}");
    }
    cc::Build::new().file("src/decoder.c").file("src/secret.c").include(ffmpeg.join("include")).warnings(true).compile("openaurga_c");
    make_icon(&root.join("../../assets/icon-512.png"));
    println!("cargo:rustc-link-search=native={}", ffmpeg.join("lib").display());
    println!("cargo:rustc-link-lib=static=avcodec");
    println!("cargo:rustc-link-lib=static=avutil");
    println!("cargo:rustc-link-lib=m");
}

/// The window's icon, as plain pixels.
#[cfg(target_os = "linux")]
fn make_icon(from: &std::path::Path) {
    println!("cargo:rerun-if-changed={}", from.display());
    let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(from).unwrap())).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height, info.color_type), (512, 512, png::ColorType::Rgba));
    // Every new pixel is the average of a square of four by four, weighted by how solid they are.
    let mut small = Vec::new();
    for (y, x) in (0..128).flat_map(|y| (0..128).map(move |x| (y, x))) {
        let square = (0..16).map(|i| &pixels[((y * 4 + i / 4) * 512 + x * 4 + i % 4) * 4..][..4]);
        let alpha: u32 = square.clone().map(|p| u32::from(p[3])).sum();
        for c in 0..3 {
            let sum: u32 = square.clone().map(|p| u32::from(p[c]) * u32::from(p[3])).sum();
            small.push((sum / alpha.max(1)) as u8);
        }
        small.push((alpha / 16) as u8);
    }
    std::fs::write(PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.rgba"), small).unwrap();
}
