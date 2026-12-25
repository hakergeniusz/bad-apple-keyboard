//! Evision "V2" 64-byte report protocol spoken by the GK630K (USB 3299:4E5A).
//! Ported from the reverse engineering notes in the bad-apple-keyboard repo
//! (gk630k.py / research/hivectl-constants.py).
//!
//! Packet layout (64 bytes):
//!   [0]    report id 0x04
//!   [1..2] checksum: sum of bytes 3..=63, mod 0x10000, little endian
//!   [3]    command
//!   [4]    data size (or requested size)
//!   [5..6] offset, little endian
//!   [7]    0x00
//!   [8..]  payload (max 56 bytes)

pub const VID: u16 = 0x3299;
pub const PID: u16 = 0x4E5A;

pub const REPORT_ID: u8 = 0x04;
pub const PACKET_SIZE: usize = 64;
pub const HEADER_SIZE: usize = 8;
pub const CHUNK_SIZE: usize = PACKET_SIZE - HEADER_SIZE; // 56

pub const CMD_BEGIN_CONFIG: u8 = 0x01;
pub const CMD_END_CONFIG: u8 = 0x02;
pub const CMD_READ_CONFIG: u8 = 0x05;
pub const CMD_WRITE_CONFIG: u8 = 0x06;
pub const CMD_READ_KEYMAP: u8 = 0x07;
pub const CMD_READ_CUSTOM_LEDS: u8 = 0x0A;
pub const CMD_WRITE_CUSTOM_LEDS: u8 = 0x0B;
pub const CMD_SEND_FRAME: u8 = 0x12;
pub const CMD_END_FRAME: u8 = 0x13;

pub const NUM_SLOTS: usize = 128;
pub const FRAME_SIZE: usize = NUM_SLOTS * 3; // 384
pub const CONFIG_SIZE: usize = 0xC0;

pub const OFFSET_ACTIVE_PROFILE: usize = 0x00;
pub const PROFILE_OFFSETS: [usize; 3] = [0x01, 0x41, 0x81];
pub const LIGHTING_FIELDS: usize = 8;

// Profile field offsets within a profile block.
pub const P_MODE: usize = 0;
pub const P_BRIGHTNESS: usize = 1;
pub const P_SPEED: usize = 2;
pub const P_DIRECTION: usize = 3;
pub const P_RAINBOW: usize = 4;
pub const P_RED: usize = 5;
pub const P_GREEN: usize = 6;
pub const P_BLUE: usize = 7;

pub const MAX_BRIGHTNESS: u8 = 4;
pub const MAX_SPEED: u8 = 5;

/// Built-in hardware lighting modes: (id, display name).
pub const LIGHTING_MODES: &[(u8, &str)] = &[
    (0x00, "Off"),
    (0x01, "Wave"),
    (0x02, "Clouds"),
    (0x03, "Winding paths"),
    (0x04, "Spectrum cycle"),
    (0x05, "Breathing"),
    (0x06, "Static"),
    (0x07, "Key reactive"),
    (0x08, "Ripple"),
    (0x09, "Line reactive"),
    (0x0A, "Starlight fast"),
    (0x0B, "Flowers"),
    (0x0C, "Vertical wave"),
    (0x0D, "Hurricane"),
    (0x0E, "Accumulate"),
    (0x0F, "Starlight slow"),
    (0x10, "Visor"),
    (0x11, "Surmount"),
    (0x12, "Rainbow circle"),
    (0x14, "Custom (per-key)"),
];

pub const MODE_CUSTOM: u8 = 0x14;

pub fn mode_name(id: u8) -> &'static str {
    LIGHTING_MODES
        .iter()
        .find(|(m, _)| *m == id)
        .map(|(_, n)| *n)
        .unwrap_or("Unknown")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    pub mode: u8,
    pub brightness: u8,
    pub speed: u8,
    pub direction: u8,
    pub rainbow: bool,
    pub color: [u8; 3],
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            mode: 0x04,
            brightness: 4,
            speed: 3,
            direction: 0,
            rainbow: false,
            color: [255, 255, 255],
        }
    }
}

impl Profile {
    pub fn from_bytes(b: &[u8]) -> Self {
        assert!(b.len() >= LIGHTING_FIELDS);
        Self {
            mode: b[P_MODE],
            brightness: b[P_BRIGHTNESS],
            speed: b[P_SPEED],
            direction: b[P_DIRECTION],
            rainbow: b[P_RAINBOW] != 0,
            color: [b[P_RED], b[P_GREEN], b[P_BLUE]],
        }
    }

    pub fn to_bytes(&self) -> [u8; LIGHTING_FIELDS] {
        [
            self.mode,
            self.brightness,
            self.speed,
            self.direction,
            self.rainbow as u8,
            self.color[0],
            self.color[1],
            self.color[2],
        ]
    }
}

/// Parsed contents of the config space (0xC0 bytes).
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct Config {
    pub active_profile: u8,
    pub profiles: [Profile; 3],
}

#[allow(dead_code)]
impl Config {
    pub fn parse(buf: &[u8]) -> Option<Self> {
        if buf.len() < CONFIG_SIZE {
            return None;
        }
        let offset = |i: usize| PROFILE_OFFSETS[i];
        Some(Self {
            active_profile: buf[OFFSET_ACTIVE_PROFILE].min(2),
            profiles: [
                Profile::from_bytes(&buf[offset(0)..offset(0) + LIGHTING_FIELDS]),
                Profile::from_bytes(&buf[offset(1)..offset(1) + LIGHTING_FIELDS]),
                Profile::from_bytes(&buf[offset(2)..offset(2) + LIGHTING_FIELDS]),
            ],
        })
    }
}

/// Build a 64-byte report with checksum filled in.
pub fn build_packet(cmd: u8, offset: u16, data: &[u8], size: Option<u8>) -> [u8; PACKET_SIZE] {
    let mut pkt = [0u8; PACKET_SIZE];
    pkt[0] = REPORT_ID;
    pkt[3] = cmd;
    pkt[4] = size.unwrap_or(data.len() as u8);
    pkt[5] = (offset & 0xFF) as u8;
    pkt[6] = ((offset >> 8) & 0xFF) as u8;
    pkt[HEADER_SIZE..HEADER_SIZE + data.len()].copy_from_slice(data);
    let ck = pkt[3..].iter().fold(0u32, |acc, &b| acc + b as u32) & 0xFFFF;
    pkt[1] = (ck & 0xFF) as u8;
    pkt[2] = (ck >> 8) as u8;
    pkt
}

/// Validate a reply packet: report id, command echo and offset echo.
pub fn packet_matches(resp: &[u8], cmd: u8, offset: u16) -> bool {
    resp.len() == PACKET_SIZE
        && resp[0] == REPORT_ID
        && resp[3] == cmd
        && u16::from_le_bytes([resp[5], resp[6]]) == offset
}

#[cfg(test)]
pub fn packet_checksum_ok(pkt: &[u8]) -> bool {
    if pkt.len() < PACKET_SIZE {
        return false;
    }
    let ck = pkt[3..].iter().fold(0u32, |acc, &b| acc + b as u32) & 0xFFFF;
    pkt[1] == (ck & 0xFF) as u8 && pkt[2] == ((ck >> 8) & 0xFF) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_roundtrip() {
        let data = [0xAA, 0xBB, 0xCC];
        let pkt = build_packet(CMD_WRITE_CONFIG, 0x0041, &data, None);
        assert!(packet_checksum_ok(&pkt));
        assert!(packet_matches(&pkt, CMD_WRITE_CONFIG, 0x0041));
        assert!(!packet_matches(&pkt, CMD_READ_CONFIG, 0x0041));
        assert_eq!(&pkt[8..11], &data);
    }

    #[test]
    fn config_parse_roundtrip() {
        let mut raw = [0u8; CONFIG_SIZE];
        raw[0] = 2; // active profile
        for (i, slot) in PROFILE_OFFSETS.iter().enumerate() {
            let p = Profile {
                mode: 0x01 + i as u8,
                brightness: 4 - i as u8,
                speed: 2,
                direction: i as u8,
                rainbow: i == 1,
                color: [10 * (i as u8 + 1), 20, 30],
            };
            raw[*slot..*slot + LIGHTING_FIELDS].copy_from_slice(&p.to_bytes());
        }
        let cfg = Config::parse(&raw).unwrap();
        assert_eq!(cfg.active_profile, 2);
        assert_eq!(cfg.profiles[0].mode, 0x01);
        assert_eq!(cfg.profiles[1].brightness, 3);
        assert!(cfg.profiles[1].rainbow);
        assert_eq!(cfg.profiles[2].color, [30, 20, 30]);
    }
}
