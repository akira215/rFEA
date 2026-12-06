//! Regenerates the platform-specific app-icon containers from the PNG set.
//!
//! Run it after replacing any file in `res/icons/app/png/`:
//!
//! ```text
//! cargo run --bin gen_app_icons
//! ```
//!
//! - input : `res/icons/app/png/rfea_<size>.png`
//! - output: `res/icons/app/rfea.ico`  (Windows, 16..256 px, PNG-compressed)
//! - output: `res/icons/app/rfea.icns` (macOS, 32..512 px, PNG payload chunks)
//!
//! Both containers are written by hand with `std` only, so the icons can be
//! regenerated on Windows, Linux or macOS without `iconutil`, ImageMagick or
//! Python being installed.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

/// Directory holding the master PNG set (relative to the package root).
const PNG_DIR: &str = "res/icons/app/png";

/// Windows icon container embedded into the executable by `build.rs`.
const ICO_FILE: &str = "res/icons/app/rfea.ico";

/// macOS application-bundle icon.
const ICNS_FILE: &str = "res/icons/app/rfea.icns";

/// Sizes embedded in the Windows `.ico` (ICO cannot encode more than 256 px).
const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// `(chunk type, pixel size)` pairs for the macOS `.icns` container.
///
/// The `ic..` chunk types accept PNG payloads; `ic11`..`ic14` are the 2x
/// ("retina") variants of 16/32/128/256 px.
const ICNS_CHUNKS: [(&[u8; 4], u32); 7] = [
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic13", 256),
    (b"ic08", 256),
    (b"ic14", 512),
    (b"ic09", 512),
];

/// Regenerates `rfea.ico` and `rfea.icns`.
///
/// # Errors
///
/// Returns an error if a source PNG is missing, is not a square PNG of the
/// expected size, or if an output file cannot be written.
fn main() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let png_dir = root.join(PNG_DIR);

    let ico_pngs = ICO_SIZES
        .iter()
        .map(|&size| load_png(&png_dir, size))
        .collect::<Result<Vec<_>, _>>()?;

    let mut icns_pngs = Vec::with_capacity(ICNS_CHUNKS.len());
    for (_, size) in ICNS_CHUNKS {
        icns_pngs.push(load_png(&png_dir, size)?);
    }

    write(&root.join(ICO_FILE), &build_ico(&ico_pngs))?;
    write(&root.join(ICNS_FILE), &build_icns(&icns_pngs))?;

    Ok(())
}

/// Reads `rfea_<size>.png` and verifies that it really is a `size` square PNG.
fn load_png(dir: &Path, size: u32) -> Result<Vec<u8>, Box<dyn Error>> {
    let path: PathBuf = dir.join(format!("rfea_{size}.png"));
    let bytes = fs::read(&path)?;
    let (width, height) = png_size(&bytes)?;
    if width != size || height != size {
        return Err(format!(
            "{} is {width}x{height}, expected {size}x{size}",
            path.display()
        )
        .into());
    }
    Ok(bytes)
}

/// Parses the `IHDR` chunk of a PNG (the only metadata the generator needs).
fn png_size(bytes: &[u8]) -> Result<(u32, u32), Box<dyn Error>> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

    let header = bytes.get(..24).ok_or("PNG file is truncated")?;
    if header[..8] != SIGNATURE || &header[12..16] != b"IHDR" {
        return Err("not a PNG file (bad signature or missing IHDR chunk)".into());
    }

    let width = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
    let height = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
    Ok((width, height))
}

/// Assembles an `.ico` container from PNG payloads given in [`ICO_SIZES`] order.
fn build_ico(pngs: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved, must be 0
    out.extend_from_slice(&1u16.to_le_bytes()); // resource type: 1 = icon
    out.extend_from_slice(&(pngs.len() as u16).to_le_bytes()); // image count

    let mut offset = 6 + 16 * pngs.len();
    for (size, png) in ICO_SIZES.iter().zip(pngs) {
        // A directory entry stores 0 for 256 px, everything else stores the size.
        let edge = if *size >= 256 { 0 } else { *size as u8 };
        out.push(edge); // width
        out.push(edge); // height
        out.push(0); // palette entries (0 = true colour)
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(png.len() as u32).to_le_bytes()); // payload size
        out.extend_from_slice(&(offset as u32).to_le_bytes()); // payload offset
        offset += png.len();
    }

    for png in pngs {
        out.extend_from_slice(png);
    }
    out
}

/// Assembles an `.icns` container from PNG payloads given in [`ICNS_CHUNKS`] order.
fn build_icns(pngs: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for ((chunk_type, _), png) in ICNS_CHUNKS.iter().zip(pngs) {
        body.extend_from_slice(*chunk_type);
        body.extend_from_slice(&((png.len() + 8) as u32).to_be_bytes()); // header + data
        body.extend_from_slice(png);
    }

    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(&body);
    out
}

/// Writes a generated container and reports its size.
fn write(path: &Path, bytes: &[u8]) -> Result<(), Box<dyn Error>> {
    fs::write(path, bytes)?;
    println!("wrote {} ({} bytes)", path.display(), bytes.len());
    Ok(())
}
