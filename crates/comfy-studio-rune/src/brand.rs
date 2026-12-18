use rune::Icon;
use std::{fs, io, path::Path};

pub type Rgb = [u8; 3];
const fn rgb(n: u32) -> Rgb {
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}
// Heart with a four-point glint. The SVG and the native icon share a 128 unit grid.
const TILE_TOP: Rgb = rgb(0x39243e);
const TILE_BOTTOM: Rgb = rgb(0x100e17);
const HEART: Rgb = rgb(0xff488e);
const GLINT: Rgb = rgb(0xfff8fc);
const TILE_RADIUS: f32 = 29.;

pub static MARK: Icon = Icon {
    name: "STUDIO_HEART",
    view: 128.0,
    body: r#"<path fill="currentColor" fill-rule="evenodd" d="M64 34A25 25 0 1 0 26.32 66.68L64 104.36L101.68 66.68A25 25 0 1 0 64 34ZM64 40Q64 62 42 62Q64 62 64 84Q64 62 86 62Q64 62 64 40Z"/>"#,
};

fn mark_color(x: f32, y: f32) -> Option<Rgb> {
    let dx = (x - 64.).abs();
    let dy = y - 49.;
    // Two circular lobes joined by their 45 degree tangents.
    if (dx - 20.).powi(2) + dy * dy > 625.
        && !(dy >= 0. && dx <= 37.678 && dx + dy <= 55.355)
    {
        return None;
    }
    let glint = dx.sqrt() + (y - 62.).abs().sqrt() <= 22_f32.sqrt();
    Some(if glint { GLINT } else { HEART })
}

fn rounded(x: f32, y: f32, b: f32, r: f32) -> bool {
    let (u, v) = ((x.abs() - b + r).max(0.), (y.abs() - b + r).max(0.));
    u * u + v * v <= r * r
}
pub fn rgba(size: u32, scale: f32) -> Vec<u8> {
    raster(size, scale, true)
}

fn raster(size: u32, scale: f32, rounded_tile: bool) -> Vec<u8> {
    let device = 128. / size as f32 / scale;
    let coords: Vec<_> = (0..size * 4)
        .map(|i| (i as f32 * 0.25 + 0.125) * device + 64. - 64. / scale)
        .collect();
    let mut bytes = Vec::with_capacity(size as usize * size as usize * 4);
    for ys in coords.chunks_exact(4) {
        for xs in coords.chunks_exact(4) {
            let mut sum = [0.; 3];
            let mut count = 0u32;
            for &y in ys {
                for &x in xs {
                    if rounded_tile && !rounded(x - 64., y - 64., 64., TILE_RADIUS) {
                        continue;
                    }
                    count += 1;
                    let mark = mark_color(x, y);
                    let rim = rounded_tile && !rounded(x - 64., y - 64., 62., 27.);
                    for i in 0..3 {
                        let top = TILE_TOP[i] as f32;
                        let tile = top + (TILE_BOTTOM[i] as f32 - top) * y / 128.;
                        sum[i] += if let Some(color) = mark {
                            color[i] as f32
                        } else if rim {
                            tile * 0.88 + 255. * 0.12
                        } else {
                            tile
                        };
                    }
                }
            }
            bytes.extend(sum.map(|s| (s / count.max(1) as f32).round() as u8));
            bytes.push(((count * 255 + 8) / 16) as u8);
        }
    }
    bytes
}
fn bitmap(n: u32) -> Vec<u8> {
    let pixels = rgba(n, 1.);
    let mut out = Vec::new();
    for v in [40, n, n * 2, 0x00200001, 0, 0, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes())
    }
    for row in pixels.chunks_exact(n as usize * 4).rev() {
        for c in row.chunks_exact(4) {
            out.extend([c[2], c[1], c[0], c[3]])
        }
    }
    out.resize(out.len() + (n * n.div_ceil(32) * 4) as usize, 0);
    out
}
pub fn export(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let png = |n, s| crate::rgba_to_png(n, n, &rgba(n, s));
    for (name, n) in [
        ("icon.png", 1024),
        ("32x32.png", 32),
        ("128x128.png", 128),
        ("128x128@2x.png", 256),
    ] {
        fs::write(dir.join(name), png(n, 1.))?
    }
    // iOS supplies the mask. Its asset must be opaque RGB, without an alpha channel.
    let pixels = raster(1024, 1., false);
    let rgb: Vec<_> = pixels.chunks_exact(4).flat_map(|p| &p[..3]).copied().collect();
    image::save_buffer(dir.join("AppIcon-1024.png"), &rgb, 1024, 1024, image::ColorType::Rgb8)
        .map_err(io::Error::other)?;
    let mut ico = vec![0, 0, 1, 0, 9, 0];
    let mut payload = Vec::new();
    for n in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
        let data = if n == 256 { png(n, 1.) } else { bitmap(n) };
        ico.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((data.len() as u32).to_le_bytes());
        ico.extend((150 + payload.len() as u32).to_le_bytes());
        payload.extend(data);
    }
    ico.extend(payload);
    fs::write(dir.join("icon.ico"), ico)?;
    let mut icns = b"icns\0\0\0\0".to_vec();
    for (tag, n) in [
        (b"ic11", 32),
        (b"ic12", 64),
        (b"ic07", 128),
        (b"ic13", 256),
        (b"ic08", 256),
        (b"ic14", 512),
        (b"ic09", 512),
        (b"ic10", 1024),
    ] {
        let data = png(n, 0.8046875);
        icns.extend(tag);
        icns.extend((8 + data.len() as u32).to_be_bytes());
        icns.extend(data);
    }
    let len = icns.len() as u32;
    icns[4..8].copy_from_slice(&len.to_be_bytes());
    fs::write(dir.join("icon.icns"), icns)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mark_geometry_and_small_size() {
        let p = rgba(128, 1.);
        let at = |x: usize, y: usize| &p[(y * 128 + x) * 4..(y * 128 + x + 1) * 4];
        assert_eq!(at(42, 52), [255, 72, 142, 255]);
        assert_eq!(at(64, 62), [255, 248, 252, 255]);
        assert_eq!(at(2, 2), [0, 0, 0, 0]);
        assert!(
            rgba(16, 1.)
                .chunks_exact(4)
                .filter(|p| p[..3].iter().zip(HEART).all(|(v, t)| v.abs_diff(t) <= 24))
                .count()
                >= 6
        );
    }
}
/// The ICNS already contains the padded 512 px PNG used by the Dock.
#[cfg(target_os = "macos")]
pub fn mac_runtime_icon() -> Vec<u8> {
    let mut entries = &include_bytes!("../assets/icons/icon.icns")[8..];
    while entries.len() >= 8 {
        let len = u32::from_be_bytes(entries[4..8].try_into().unwrap()) as usize;
        let Some(body) = entries.get(8..len) else { break };
        if &entries[..4] == b"ic09" {
            return body.to_vec();
        }
        entries = &entries[len..];
    }
    include_bytes!("../assets/icons/128x128@2x.png").to_vec()
}
