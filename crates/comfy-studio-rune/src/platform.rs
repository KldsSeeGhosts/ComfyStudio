//! Which platform's conventions the window follows. On macOS the shell is a Mac window: a
//! sidebar that runs the full height with the traffic lights in it, a toolbar beside it,
//! a menu bar and native context menus. Elsewhere it keeps the rail and top bar.
//!
//! `COMFY_MAC_PREVIEW=1` lays a run out as macOS does on any platform, so headless scenes can
//! show the Mac shell (add `--chrome` to draw where the traffic lights go), and
//! `COMFY_RAIL_PREVIEW=1` shows the rail shell on a Mac.

use std::sync::OnceLock;

/// Whether the window is laid out as a Mac window. `COMFY_RAIL_PREVIEW=1` lays a run out
/// with the rail and top bar on a Mac, so headless scenes match a Windows capture.
pub fn mac() -> bool {
    static MAC: OnceLock<bool> = OnceLock::new();
    *MAC.get_or_init(|| {
        (cfg!(target_os = "macos") || std::env::var_os("COMFY_MAC_PREVIEW").is_some())
            && std::env::var_os("COMFY_RAIL_PREVIEW").is_none()
    })
}

/// Whether the window is see-through, so the sidebar's glass shows the desktop behind it. Off
/// by default: the sidebar matches the app's own theme. Only on macOS, and only when asked
/// for with `COMFY_STUDIO_GLASS=1`.
pub fn translucent() -> bool {
    cfg!(target_os = "macos") && std::env::var_os("COMFY_STUDIO_GLASS").is_some()
}

/// Where macOS draws the close button, in points from the window's top-left: inside the
/// sidebar's top corner, as macOS 26 places it in a window with a floating sidebar.
pub const TRAFFIC_LIGHTS: (f32, f32) = (20.0, 19.0);
/// The trailing edge of the three traffic lights (close at x, two more on a 23 point pitch,
/// each 14 points wide).
pub const TRAFFIC_LIGHTS_END: f32 = TRAFFIC_LIGHTS.0 + 2.0 * 23.0 + 14.0;
