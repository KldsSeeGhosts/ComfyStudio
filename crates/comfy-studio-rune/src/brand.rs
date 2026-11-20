use rune::Icon;
use std::{fs, io, path::Path};

pub type Rgb = [u8; 3];
const fn rgb(n: u32) -> Rgb {
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}
pub const TILE_TOP: Rgb = rgb(0x2a2a2a);
pub const TILE_BOTTOM: Rgb = rgb(0x0e0e0e);
pub const RING: Rgb = rgb(0xf4f4f4);
pub const TAKE: Rgb = rgb(0x5571ff);
pub const RING_CENTER: [f32; 2] = [60., 64.];
pub const RING_OUTER: f32 = 45.;
pub const RING_INNER: f32 = 27.;
pub const RING_GAP_HALF_DEG: f32 = 42.;
pub const TAKE_RECT: [f32; 4] = [85., 49., 30., 30.];
pub const TAKE_RADIUS: f32 = 8.5;
pub const TILE_RADIUS: f32 = 29.;

pub static MARK_DARK: Icon = Icon {
    name: "MARK_DARK",
    view: 128.0,
    body: r##"<path d="M93.44 33.89A45 45 0 1 0 93.44 94.11L80.06 82.07A27 27 0 1 1 80.06 45.93Z" fill="currentColor"/><rect x="85" y="49" width="30" height="30" rx="8.5" fill="#5571ff"/>"##,
};
pub static MARK_LIGHT: Icon = Icon {
    name: "MARK_LIGHT",
    view: 128.0,
    body: r##"<path d="M93.44 33.89A45 45 0 1 0 93.44 94.11L80.06 82.07A27 27 0 1 1 80.06 45.93Z" fill="currentColor"/><rect x="85" y="49" width="30" height="30" rx="8.5" fill="#3a57e8"/>"##,
};
fn rounded(x: f32, y: f32, b: f32, r: f32) -> bool {
    let (u, v) = ((x.abs() - b + r).max(0.), (y.abs() - b + r).max(0.));
    u * u + v * v <= r * r
}
pub fn rgba(size: u32, scale: f32) -> Vec<u8> {
    let device = 128. / size as f32 / scale;
    let gap = RING_GAP_HALF_DEG.to_radians().tan();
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
                    if !rounded(x - 64., y - 64., 64., TILE_RADIUS) {
                        continue;
                    }
                    count += 1;
                    let (dx, dy) = (x - RING_CENTER[0], y - RING_CENTER[1]);
                    let d = dx * dx + dy * dy;
                    let color = if rounded(
                        x - TAKE_RECT[0] - 15.,
                        y - TAKE_RECT[1] - 15.,
                        15.,
                        TAKE_RADIUS,
                    ) {
                        TAKE.map(f32::from)
                    } else if (RING_INNER * RING_INNER..=RING_OUTER * RING_OUTER).contains(&d)
                        && (dx < 0. || dy.abs() > dx * gap)
                    {
                        RING.map(f32::from)
                    } else {
                        let mut v = TILE_TOP[0] as f32
                            + (TILE_BOTTOM[0] as f32 - TILE_TOP[0] as f32) * y / 128.;
                        if !rounded(x - 64., y - 64., 62., 27.) {
                            v = v * 0.88 + 255. * 0.12
                        };
                        [v; 3]
                    };
                    for i in 0..3 {
                        sum[i] += color[i]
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
        assert_eq!(at(100, 64), [85, 113, 255, 255]);
        assert_eq!(at(15, 64), [244, 244, 244, 255]);
        assert_eq!(at(60, 64), [28, 28, 28, 255]);
        assert_eq!(at(2, 2), [0, 0, 0, 0]);
        assert!(
            rgba(16, 1.)
                .chunks_exact(4)
                .filter(|p| p[..3].iter().zip(TAKE).all(|(v, t)| v.abs_diff(t) <= 24))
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
