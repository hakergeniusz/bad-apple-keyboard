//! Colors for the Cairo-drawn keyboard matrix.
//!
//! All GTK/libadwaita widgets use the system theme directly. The keyboard
//! canvas needs explicit RGB values, so we follow `AdwStyleManager::is_dark()`
//! and the GNOME `accent-color` setting.

pub type Rgb = (f64, f64, f64);

#[derive(Clone, Copy)]
pub struct Palette {
    pub border: Rgb,
    pub fg_dim: Rgb,
    pub key_off_bg: Rgb,
    pub key_off_border: Rgb,
    pub unmapped_bg: Rgb,
}

fn hex(h: u32) -> Rgb {
    (((h >> 16) & 0xFF) as f64 / 255.0, ((h >> 8) & 0xFF) as f64 / 255.0, (h & 0xFF) as f64 / 255.0)
}

impl Palette {
    pub fn detect(dark: bool) -> Self {
        Self::for_mode(dark)
    }

    pub fn for_mode(dark: bool) -> Self {
        if dark {
            Self {
                border: hex(0x454545),
                fg_dim: hex(0x999999),
                key_off_bg: hex(0x353535),
                key_off_border: hex(0x4a4a4a),
                unmapped_bg: hex(0x242424),
            }
        } else {
            Self {
                border: hex(0xd0d0d0),
                fg_dim: hex(0x6e6e6e),
                key_off_bg: hex(0xf2f2f2),
                key_off_border: hex(0xc8c8c8),
                unmapped_bg: hex(0xeeeeee),
            }
        }
    }
}
