//! Live per-key frame generators for streaming effects (RAM-only, cmd 0x12).

use std::f32::consts::PI;
use std::time::Instant;

use crate::layout::effect_points;
use crate::protocol::FRAME_SIZE;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EffectKind {
    Plasma,
    Fire,
    RainbowWave,
    Breathe,
    BadApple,
}

impl EffectKind {
    pub fn label(self) -> &'static str {
        match self {
            EffectKind::Plasma => "Plasma",
            EffectKind::Fire => "Fire",
            EffectKind::RainbowWave => "Rainbow wave",
            EffectKind::Breathe => "Breathe",
            EffectKind::BadApple => "Bad Apple",
        }
    }
}

pub const FRAME_DT: std::time::Duration = std::time::Duration::from_millis(33);

const FIRE_W: usize = 34;
const FIRE_H: usize = 14;
const FIRE_MAX: i16 = 36;

pub struct ActiveEffect {
    pub kind: EffectKind,
    pub started: Instant,
    pub next_frame: Instant,
    pub frame_idx: usize,
    pub total_frames: Option<usize>,
    /// Breathe base color.
    pub color: [u8; 3],
    fire_heat: Vec<i16>,
    rng: u64,
    badapple: Vec<u8>,
}

impl ActiveEffect {
    pub fn new(kind: EffectKind, color: [u8; 3]) -> Self {
        Self {
            kind,
            started: Instant::now(),
            next_frame: Instant::now(),
            frame_idx: 0,
            total_frames: None,
            color,
            fire_heat: vec![0; FIRE_W * FIRE_H],
            rng: 0x9E3779B97F4A7C15,
            badapple: Vec::new(),
        }
    }

    pub fn with_badapple(mut self, frames: Vec<u8>) -> Self {
        self.total_frames = Some(frames.len() / FRAME_SIZE);
        self.badapple = frames;
        self
    }

    fn rand(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }

    pub fn render_frame(&mut self) -> [u8; FRAME_SIZE] {
        let mut frame = [0u8; FRAME_SIZE];
        let t = self.started.elapsed().as_secs_f32();
        match self.kind {
            EffectKind::Plasma => {
                for &(slot, nx, ny) in effect_points() {
                    let sin = |x: f32| x.sin();
                    let v = (sin(nx * 6.0 + t * 1.7)
                        + sin(ny * 8.0 - t * 1.3)
                        + sin((nx + ny) * 5.0 + t * 0.9)
                        + sin(nx.hypot(ny) * 9.0 - t * 2.1))
                        / 4.0;
                    let v01 = (v + 1.0) * 0.5;
                    let hue = (v01 + t * 0.05).rem_euclid(1.0);
                    let sat = 0.75 + 0.25 * sin(t * 0.8 + nx * 3.0);
                    let val = 0.55 + 0.45 * v01;
                    let [r, g, b] = hsv_to_rgb(hue, sat, val);
                    set_px(&mut frame, slot, r, g, b);
                }
            }
            EffectKind::Fire => {
                self.step_fire();
                for &(slot, nx, ny) in effect_points() {
                    let gx = ((nx * (FIRE_W - 1) as f32) as usize).min(FIRE_W - 1);
                    let gy = ((ny * (FIRE_H - 1) as f32) as usize).min(FIRE_H - 1);
                    let h = self.fire_heat[gy * FIRE_W + gx].clamp(0, FIRE_MAX) as usize;
                    let [r, g, b] = fire_palette(h);
                    set_px(&mut frame, slot, r, g, b);
                }
            }
            EffectKind::RainbowWave => {
                for &(slot, nx, ny) in effect_points() {
                    let hue = (nx * 1.6 + ny * 0.6 + t * 0.22).rem_euclid(1.0);
                    let [r, g, b] = hsv_to_rgb(hue, 1.0, 1.0);
                    set_px(&mut frame, slot, r, g, b);
                }
            }
            EffectKind::Breathe => {
                let k = 0.12 + 0.88 * (0.5 + 0.5 * (t * (2.0 * PI / 2.6)).sin());
                let [r, g, b] = self.color;
                let r = (r as f32 * k) as u8;
                let g = (g as f32 * k) as u8;
                let b = (b as f32 * k) as u8;
                for &(slot, _, _) in effect_points() {
                    set_px(&mut frame, slot, r, g, b);
                }
            }
            EffectKind::BadApple => {
                let start = self.frame_idx * FRAME_SIZE;
                let end = (start + FRAME_SIZE).min(self.badapple.len());
                if start < end {
                    frame[..end - start].copy_from_slice(&self.badapple[start..end]);
                }
            }
        }
        frame
    }

    fn step_fire(&mut self) {
        let wind = (self.started.elapsed().as_secs_f32() * 0.7).sin() * 2.0
            + (self.started.elapsed().as_secs_f32() * 2.3).sin() * 1.0;
        // Fuel bed along the bottom, with flicker and occasional flare-ups.
        for x in 0..FIRE_W {
            let mut base = FIRE_MAX - (self.rand() % 7) as i16;
            if self.rand() % 100 < 6 {
                base = FIRE_MAX;
            }
            self.fire_heat[(FIRE_H - 1) * FIRE_W + x] = base;
            let below = fire_idx(FIRE_H - 2, x);
            let v = self.fire_heat[below].max(base - 2 - (self.rand() % 7) as i16);
            self.fire_heat[below] = v;
        }
        for y in (0..FIRE_H - 2).rev() {
            let shift = (wind * (FIRE_H - 1 - y) as f32 / FIRE_H as f32) as i32
                + (self.rand() % 3) as i32 - 1;
            for x in 0..FIRE_W {
                let src_x = (x as i32 + shift).clamp(0, FIRE_W as i32 - 1) as usize;
                let src = self.fire_heat[(y + 1) * FIRE_W + src_x];
                let decay = (self.rand() % 3) as i16 + if y < FIRE_H / 2 { 1 } else { 0 };
                self.fire_heat[y * FIRE_W + x] = (src - decay).max(0);
            }
        }
    }
}

fn fire_idx(y: usize, x: usize) -> usize {
    y * FIRE_W + x
}

fn set_px(frame: &mut [u8; FRAME_SIZE], slot: usize, r: u8, g: u8, b: u8) {
    let o = slot * 3;
    frame[o] = r;
    frame[o + 1] = g;
    frame[o + 2] = b;
}

/// HSV -> RGB, h in [0,1), s/v in [0,1].
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor() as i32;
    let f = h - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8]
}



/// Doom-fire style heat palette, index 0..=36.
fn fire_palette(heat: usize) -> [u8; 3] {
    let stops: [(u8, u8, u8, u8); 6] = [
        (0, 0, 0, 0),
        (8, 120, 10, 0),
        (16, 230, 60, 0),
        (24, 255, 160, 20),
        (30, 255, 230, 120),
        (36, 255, 255, 240),
    ];
    let h = heat as f32;
    for w in stops.windows(2) {
        let (h0, r0, g0, b0) = w[0];
        let (h1, r1, g1, b1) = w[1];
        if h <= h1 as f32 {
            let t = (h - h0 as f32) / (h1 - h0).max(1) as f32;
            return [
                (r0 as f32 + (r1 as f32 - r0 as f32) * t) as u8,
                (g0 as f32 + (g1 as f32 - g0 as f32) * t) as u8,
                (b0 as f32 + (b1 as f32 - b0 as f32) * t) as u8,
            ];
        }
    }
    [255, 255, 240]
}
