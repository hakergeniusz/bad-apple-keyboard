//! GK630K physical layout (ANSI TKL, matching the real keyboard):
//! main block 15u wide + 0.5u gap + 3u nav cluster = 18.5u x 6u.
//!
//! Slot numbers come from the matrix research (`gk630k_layout.py`, slot = col*8 + row).
//! On ANSI there are no ISO `#` / `<>` keys, so the extra columns from the ISO table
//! are left unmapped (placeholder caps, never painted). Wide keys keep one slot.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct KeyCap {
    /// Firmware LED slot, or None for unmapped placeholder positions.
    pub slot: Option<usize>,
    pub label: &'static str,
    /// Left edge x in key units (u), 0..18.5
    pub x: f32,
    /// Top edge y in key units (u), 0..6
    pub y: f32,
    /// Width in key units
    pub w: f32,
}

const fn k(slot: usize, label: &'static str, x: f32, y: f32, w: f32) -> KeyCap {
    KeyCap { slot: Some(slot), label, x, y, w }
}

const fn ph(label: &'static str, x: f32, y: f32, w: f32) -> KeyCap {
    KeyCap { slot: None, label, x, y, w }
}

pub fn key_caps() -> &'static [KeyCap] {
    static KEYS: OnceLock<Vec<KeyCap>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let mut v: Vec<KeyCap> = Vec::with_capacity(110);
        // Row 0: Esc, F1-F12 (groups), PrtSc / ScrLk / Pause above nav cluster.
        // Firmware slots from research: ESC c0, F1..F12 c1..c12, PRSC c13, SCRL c14, PAUS c15.
        v.push(k(0, "ESC", 0.0, 0.0, 1.0));
        let f_cols = [
            (1usize, 1.5f32), // F1 group
            (5, 6.0),         // F5 group
            (9, 10.5),        // F9 group
        ];
        for (base_col, start_x) in f_cols {
            for i in 0..4 {
                let col = base_col + i;
                v.push(k(col * 8, label_f(col), start_x + i as f32, 0.0, 1.0));
            }
        }
        v.push(k(13 * 8, "PrtSc", 15.5, 0.0, 1.0));
        v.push(k(14 * 8, "ScrLk", 16.5, 0.0, 1.0));
        v.push(k(15 * 8, "Pause", 17.5, 0.0, 1.0));

        // Row 1: ` 1..0 - = BKSP (2u) | Ins Home PgUp
        v.push(k(0 * 8 + 1, "`", 0.0, 1.0, 1.0));
        for i in 0..10 {
            v.push(k(((i + 1) * 8) + 1, label_digit(i), 1.0 + i as f32, 1.0, 1.0));
        }
        v.push(k(11 * 8 + 1, "-", 11.0, 1.0, 1.0));
        v.push(k(12 * 8 + 1, "=", 12.0, 1.0, 1.0));
        v.push(k(13 * 8 + 1, "Bksp", 13.0, 1.0, 2.0));
        v.push(k(14 * 8 + 1, "Ins", 15.5, 1.0, 1.0));
        v.push(k(15 * 8 + 1, "Home", 16.5, 1.0, 1.0));
        v.push(k(14 * 8 + 3, "PgUp", 17.5, 1.0, 1.0));

        // Row 2: Tab(1.5) Q..P [ ] \(1.5) | Del End PgDn
        v.push(k(0 * 8 + 2, "Tab", 0.0, 2.0, 1.5));
        for (i, l) in ["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"].iter().enumerate() {
            v.push(k(((i + 1) * 8) + 2, l, 1.5 + i as f32, 2.0, 1.0));
        }
        v.push(k(11 * 8 + 2, "[", 11.5, 2.0, 1.0));
        v.push(k(12 * 8 + 2, "]", 12.5, 2.0, 1.0));
        v.push(k(13 * 8 + 2, "\\", 13.5, 2.0, 1.5));
        v.push(k(14 * 8 + 2, "Del", 15.5, 2.0, 1.0));
        v.push(k(15 * 8 + 2, "End", 16.5, 2.0, 1.0));
        v.push(k(15 * 8 + 3, "PgDn", 17.5, 2.0, 1.0));

        // Row 3: Caps(1.75) A..L ; ' Enter(2.25)
        v.push(k(0 * 8 + 3, "Caps", 0.0, 3.0, 1.75));
        for (i, l) in ["A", "S", "D", "F", "G", "H", "J", "K", "L"].iter().enumerate() {
            v.push(k(((i + 1) * 8) + 3, l, 1.75 + i as f32, 3.0, 1.0));
        }
        v.push(k(10 * 8 + 3, ";", 10.75, 3.0, 1.0));
        v.push(k(11 * 8 + 3, "'", 11.75, 3.0, 1.0));
        v.push(k(13 * 8 + 3, "Enter", 12.75, 3.0, 2.25));

        // Row 4: Shift(2.25) Z..M , . / Shift(2.75) + Up arrow
        v.push(k(0 * 8 + 4, "Shift", 0.0, 4.0, 2.25));
        for (i, l) in ["Z", "X", "C", "V", "B", "N", "M"].iter().enumerate() {
            v.push(k(((i + 2) * 8) + 4, l, 2.25 + i as f32, 4.0, 1.0));
        }
        v.push(k(9 * 8 + 4, ",", 9.25, 4.0, 1.0));
        v.push(k(10 * 8 + 4, ".", 10.25, 4.0, 1.0));
        v.push(k(11 * 8 + 4, "/", 11.25, 4.0, 1.0));
        v.push(k(13 * 8 + 4, "Shift", 12.25, 4.0, 2.75));
        v.push(k(14 * 8 + 4, "↑", 16.5, 4.0, 1.0));

        // Row 5: Ctrl Win Alt Space RAlt [menu/S] [ctrl] + arrows
        v.push(k(0 * 8 + 5, "Ctrl", 0.0, 5.0, 1.25));
        v.push(k(1 * 8 + 5, "Win", 1.25, 5.0, 1.25));
        v.push(k(2 * 8 + 5, "Alt", 2.5, 5.0, 1.25));
        v.push(k(5 * 8 + 5, "", 3.75, 5.0, 6.25));
        v.push(k(12 * 8 + 5, "Alt", 10.0, 5.0, 1.25));
        v.push(k(11 * 8 + 5, "S", 11.25, 5.0, 1.25));
        v.push(ph("≡", 12.5, 5.0, 1.25));
        v.push(ph("Ctrl", 13.75, 5.0, 1.25));
        v.push(k(13 * 8 + 5, "←", 15.5, 5.0, 1.0));
        v.push(k(14 * 8 + 5, "↓", 16.5, 5.0, 1.0));
        v.push(k(15 * 8 + 5, "→", 17.5, 5.0, 1.0));

        v
    })
}

fn label_f(col: usize) -> &'static str {
    match col {
        1 => "F1",
        2 => "F2",
        3 => "F3",
        4 => "F4",
        5 => "F5",
        6 => "F6",
        7 => "F7",
        8 => "F8",
        9 => "F9",
        10 => "F10",
        11 => "F11",
        _ => "F12",
    }
}

fn label_digit(i: usize) -> &'static str {
    match i {
        0 => "1",
        1 => "2",
        2 => "3",
        3 => "4",
        4 => "5",
        5 => "6",
        6 => "7",
        7 => "8",
        8 => "9",
        _ => "0",
    }
}

/// Normalized sample points for effects: (slot, nx, ny) with nx, ny in 0..=1.
pub fn effect_points() -> &'static [(usize, f32, f32)] {
    static PTS: OnceLock<Vec<(usize, f32, f32)>> = OnceLock::new();
    PTS.get_or_init(|| {
        key_caps()
            .iter()
            .filter_map(|k| {
                k.slot.map(|s| {
                    let cx = (k.x + k.w / 2.0) / 18.5;
                    let cy = (k.y + 0.5) / 6.0;
                    (s, cx.clamp(0.0, 1.0), cy.clamp(0.0, 1.0))
                })
            })
            .collect()
    })
}
