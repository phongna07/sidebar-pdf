//! Embeds the app icon and version details in the Windows executable.
//!
//! GPUI loads icon resource 1 from the executable for the window class, and Explorer uses the
//! same resource for the .exe file. The icon is rendered from the SVG sources in assets/icon so
//! that no generated binary needs to be committed.

use std::{env, fs, path::PathBuf};

const SMALL_SVG: &str = "assets/icon/sidebar-pdf-small.svg";
const LARGE_SVG: &str = "assets/icon/sidebar-pdf.svg";
/// Small (16 px) and large (32 px) window icons at 100, 125, 150, 175, and 200% display
/// scaling, plus Explorer's larger views.
const SIZES: [u32; 11] = [16, 20, 24, 28, 32, 40, 48, 56, 64, 96, 256];
/// Below this size the simplified artwork stays readable.
const SMALL_LIMIT: u32 = 24;
/// Larger images are stored as PNG to keep the executable small.
const PNG_FROM: u32 = 96;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={SMALL_SVG}");
    println!("cargo:rerun-if-changed={LARGE_SVG}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let ico = out.join("sidebar-pdf.ico");
    fs::write(&ico, icon_file()).expect("write icon");
    let rc = out.join("sidebar-pdf.rc");
    fs::write(&rc, resource_script(&ico)).expect("write resource script");
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_optional()
        .expect("compile Windows resources");
}

fn render(svg: &str, size: u32) -> resvg::tiny_skia::Pixmap {
    let data = fs::read(svg).unwrap_or_else(|e| panic!("read {svg}: {e}"));
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default())
        .unwrap_or_else(|e| panic!("parse {svg}: {e}"));
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).expect("pixmap");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
}

/// Builds a multi-resolution .ico: 32-bit DIBs for small sizes, PNG for large ones.
fn icon_file() -> Vec<u8> {
    let images: Vec<(u32, Vec<u8>)> = SIZES
        .iter()
        .map(|&size| {
            let svg = if size <= SMALL_LIMIT {
                SMALL_SVG
            } else {
                LARGE_SVG
            };
            let pixmap = render(svg, size);
            let bytes = if size >= PNG_FROM {
                pixmap.encode_png().expect("encode PNG")
            } else {
                dib(&pixmap)
            };
            (size, bytes)
        })
        .collect();

    let mut file = Vec::new();
    file.extend(0u16.to_le_bytes()); // reserved
    file.extend(1u16.to_le_bytes()); // icon
    file.extend((images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, bytes) in &images {
        let edge = if *size >= 256 { 0 } else { *size as u8 };
        file.extend([edge, edge, 0, 0]);
        file.extend(1u16.to_le_bytes()); // planes
        file.extend(32u16.to_le_bytes()); // bits per pixel
        file.extend((bytes.len() as u32).to_le_bytes());
        file.extend(offset.to_le_bytes());
        offset += bytes.len() as u32;
    }
    for (_, bytes) in images {
        file.extend(bytes);
    }
    file
}

/// Encodes a pixmap as an icon DIB: BGRA rows bottom-up, then a 1-bit transparency mask.
fn dib(pixmap: &resvg::tiny_skia::Pixmap) -> Vec<u8> {
    let (w, h) = (pixmap.width(), pixmap.height());
    let mask_stride = w.div_ceil(32) * 4;
    let mut out = Vec::new();
    for v in [40, w, h * 2] {
        out.extend(v.to_le_bytes());
    }
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend(0u32.to_le_bytes()); // BI_RGB
    out.extend((w * h * 4 + mask_stride * h).to_le_bytes());
    out.extend([0u8; 16]); // resolution and palette fields
    let pixels = pixmap.pixels();
    for y in (0..h).rev() {
        for x in 0..w {
            let c = pixels[(y * w + x) as usize].demultiply();
            out.extend([c.blue(), c.green(), c.red(), c.alpha()]);
        }
    }
    for y in (0..h).rev() {
        let mut row = vec![0u8; mask_stride as usize];
        for x in 0..w {
            if pixels[(y * w + x) as usize].alpha() == 0 {
                row[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        out.extend(row);
    }
    out
}

fn resource_script(ico: &std::path::Path) -> String {
    let version = |key| env::var(key).unwrap().parse::<u16>().unwrap_or(0);
    let (major, minor, patch) = (
        version("CARGO_PKG_VERSION_MAJOR"),
        version("CARGO_PKG_VERSION_MINOR"),
        version("CARGO_PKG_VERSION_PATCH"),
    );
    let text = env::var("CARGO_PKG_VERSION").unwrap();
    let ico = ico.display().to_string().replace('\\', "/");
    format!(
        r#"1 ICON "{ico}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Sidebar PDF"
      VALUE "FileVersion", "{text}"
      VALUE "InternalName", "sidebar-pdf"
      VALUE "OriginalFilename", "Sidebar PDF.exe"
      VALUE "ProductName", "Sidebar PDF"
      VALUE "ProductVersion", "{text}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}
