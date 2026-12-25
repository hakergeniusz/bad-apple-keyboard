//! Device backend: hidraw transport, mock transport and a single worker thread.
//!
//! The UI never touches the device directly: it sends [`DeviceCommand`]s to the
//! worker and drains [`DeviceEvent`]s from a shared queue. Only the worker opens
//! and writes to hidraw, guaranteeing a single writer (one hidraw writer at a
//! time, as required by the firmware protocol).

use std::collections::VecDeque;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub use crate::effects::EffectKind;
use crate::effects::{ActiveEffect, FRAME_DT};
use crate::protocol::*;

pub type EventQueue = Arc<Mutex<VecDeque<DeviceEvent>>>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastLevel {
    Info,
    Success,
    Error,
}

#[derive(Clone, Debug)]
pub enum DeviceCommand {
    ConnectMock,
    ConnectHardware,
    Disconnect,
    Shutdown,
    ReadConfig,
    WriteProfileAndActivate { index: u8, profile: Profile },
    ReadCustomLeds,
    WriteCustomLeds { leds: Box<[u8; FRAME_SIZE]>, switch_active: bool },
    /// Fire-and-forget live update from the per-key editor; rapid updates are coalesced.
    LiveCustomLeds { leds: Box<[u8; FRAME_SIZE]> },
    StartEffect { kind: EffectKind, color: [u8; 3], path: Option<PathBuf> },
    StopEffect,
    RestoreBackup { config: Option<PathBuf>, custom: Option<PathBuf> },
}

#[derive(Clone, Debug)]
pub enum DeviceEvent {
    Connected {
        path: String,
        is_mock: bool,
        config: Box<[u8; CONFIG_SIZE]>,
        custom_leds: Box<[u8; FRAME_SIZE]>,
    },
    Disconnected(String),
    Config(Box<[u8; CONFIG_SIZE]>),
    CustomLeds(Box<[u8; FRAME_SIZE]>),
    ProfileWritten { index: u8, activated: bool },
    EffectFrame { frame: Box<[u8; FRAME_SIZE]> },
    EffectStarted { kind: EffectKind, total_frames: Option<usize> },
    EffectStopped,
    Toast(String, ToastLevel),
}

fn push(queue: &EventQueue, event: DeviceEvent) {
    if let Ok(mut q) = queue.lock() {
        q.push_back(event);
    }
}

pub struct DeviceHandle {
    tx: Sender<DeviceCommand>,
    pub events: EventQueue,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl DeviceHandle {
    pub fn spawn(force_mock: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let events: EventQueue = Arc::new(Mutex::new(VecDeque::new()));
        let ev_clone = events.clone();
        let worker = std::thread::Builder::new()
            .name("gk630k-device".into())
            .spawn(move || worker_main(rx, ev_clone, force_mock))
            .expect("spawn device worker");
        Self {
            tx,
            events,
            worker: Some(worker),
        }
    }

    pub fn send(&self, cmd: DeviceCommand) {
        let _ = self.tx.send(cmd);
    }
}

impl Drop for DeviceHandle {
    fn drop(&mut self) {
        let _ = self.tx.send(DeviceCommand::Shutdown);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

// ---------------------------------------------------------------------------
// Transports
// ---------------------------------------------------------------------------

trait Transport: Send {
    fn describe(&self) -> String;
    fn is_mock(&self) -> bool;
    fn query(
        &mut self,
        cmd: u8,
        offset: u16,
        data: &[u8],
        size: Option<u8>,
        timeout: Duration,
    ) -> Result<[u8; PACKET_SIZE], String>;
}

fn find_hidraw() -> Result<PathBuf, String> {
    let want = format!("HID_ID=0003:{VID:08X}:{PID:08X}");
    let mut candidates: Vec<(String, PathBuf)> = Vec::new();
    let dir = fs::read_dir("/sys/class/hidraw")
        .map_err(|e| format!("cannot read /sys/class/hidraw: {e}"))?;
    for entry in dir.flatten() {
        let uevent_path = entry.path().join("device/uevent");
        let Ok(uevent) = fs::read_to_string(&uevent_path) else {
            continue;
        };
        if !uevent.contains(&want) {
            continue;
        }
        let phys = uevent
            .lines()
            .find_map(|l| l.strip_prefix("HID_PHYS="))
            .unwrap_or("")
            .to_string();
        candidates.push((phys, PathBuf::from("/dev").join(entry.file_name())));
    }
    candidates
        .iter()
        .find(|(phys, _)| phys.ends_with("/input1") || phys.contains("input1"))
        .map(|(_, p)| p.clone())
        .ok_or_else(|| {
            if candidates.is_empty() {
                "GK630K not found (USB 3299:4E5A) — is it plugged in?".to_string()
            } else {
                "GK630K found, but the vendor interface (input1) is missing".to_string()
            }
        })
}

struct HidrawTransport {
    file: fs::File,
    path: PathBuf,
}

impl HidrawTransport {
    fn open() -> Result<Self, String> {
        let path = find_hidraw()?;
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(&path)
            .map_err(|e| {
                if e.kind() == io::ErrorKind::PermissionDenied {
                    format!(
                        "no permission for {} — install the udev rule (see README).",
                        path.display()
                    )
                } else {
                    format!("cannot open {}: {e}", path.display())
                }
            })?;
        Ok(Self { file, path })
    }

    fn drain(&mut self) {
        let mut buf = [0u8; PACKET_SIZE];
        loop {
            match self.file.read(&mut buf) {
                Ok(n) if n > 0 => continue,
                _ => break,
            }
        }
    }
}

impl Transport for HidrawTransport {
    fn describe(&self) -> String {
        self.path.display().to_string()
    }

    fn is_mock(&self) -> bool {
        false
    }

    fn query(
        &mut self,
        cmd: u8,
        offset: u16,
        data: &[u8],
        size: Option<u8>,
        timeout: Duration,
    ) -> Result<[u8; PACKET_SIZE], String> {
        assert!(data.len() <= CHUNK_SIZE, "packet payload too large");
        self.drain();

        let pkt = build_packet(cmd, offset, data, size);
        let mut written = 0usize;
        while written < pkt.len() {
            match self.file.write(&pkt[written..]) {
                Ok(n) => written += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_micros(500));
                }
                Err(e) => return Err(format!("hidraw write failed: {e}")),
            }
        }

        let deadline = Instant::now() + timeout;
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Err(format!("keyboard did not answer command 0x{cmd:02X}"));
            }
            let remaining = (deadline - now).min(Duration::from_millis(100));
            let mut pfd = libc::pollfd {
                fd: self.file.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let rc = unsafe { libc::poll(&mut pfd, 1, remaining.as_millis() as libc::c_int) };
            if rc < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(format!("poll failed: {e}"));
            }
            if rc == 0 {
                continue;
            }
            let mut buf = [0u8; PACKET_SIZE];
            match self.file.read(&mut buf) {
                Ok(n) if n == PACKET_SIZE && packet_matches(&buf, cmd, offset) => {
                    return Ok(buf);
                }
                Ok(_) => continue, // unrelated report (e.g. NKRO) — keep waiting
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(format!("hidraw read failed: {e}")),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Mock transport (simulated keyboard, persisted between runs)
// ---------------------------------------------------------------------------

const MOCK_MAGIC: &[u8; 8] = b"GK630KMK";

struct MockTransport {
    config: [u8; CONFIG_SIZE],
    custom: [u8; FRAME_SIZE],
    frame: [u8; FRAME_SIZE],
    state_path: Option<PathBuf>,
}

impl MockTransport {
    fn load() -> Self {
        let state_path = mock_state_path();
        if let Some(p) = &state_path {
            if let Ok(raw) = fs::read(p) {
                if raw.len() == MOCK_MAGIC.len() + CONFIG_SIZE + FRAME_SIZE
                    && &raw[..MOCK_MAGIC.len()] == MOCK_MAGIC
                {
                    let mut config = [0u8; CONFIG_SIZE];
                    let mut custom = [0u8; FRAME_SIZE];
                    config.copy_from_slice(&raw[8..8 + CONFIG_SIZE]);
                    custom.copy_from_slice(&raw[8 + CONFIG_SIZE..]);
                    return Self {
                        config,
                        custom,
                        frame: [0; FRAME_SIZE],
                        state_path: state_path.clone(),
                    };
                }
            }
        }
        let mut m = Self {
            config: [0; CONFIG_SIZE],
            custom: [0; FRAME_SIZE],
            frame: [0; FRAME_SIZE],
            state_path,
        };
        m.config[0] = 0; // active profile
        let profiles = [
            Profile { mode: 0x04, brightness: 4, speed: 3, direction: 0, rainbow: false, color: [255, 255, 255] },
            Profile { mode: 0x06, brightness: 4, speed: 2, direction: 0, rainbow: false, color: [53, 132, 228] },
            Profile { mode: 0x14, brightness: 4, speed: 2, direction: 0, rainbow: false, color: [255, 128, 0] },
        ];
        for (i, p) in profiles.iter().enumerate() {
            let off = PROFILE_OFFSETS[i];
            m.config[off..off + LIGHTING_FIELDS].copy_from_slice(&p.to_bytes());
        }
        // Pre-fill custom LEDs with a rainbow gradient.
        for (col, _) in (0..16).zip(0..) {
            for row in 0..6 {
                let slot = col * 8 + row;
                if slot < NUM_SLOTS {
                    let hue = col as f32 / 16.0;
                    let [r, g, b] = crate::effects::hsv_to_rgb(hue, 1.0, 0.85);
                    let o = slot * 3;
                    m.custom[o..o + 3].copy_from_slice(&[r, g, b]);
                }
            }
        }
        m.persist();
        m
    }

    fn persist(&self) {
        let Some(p) = &self.state_path else { return };
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut raw = Vec::with_capacity(MOCK_MAGIC.len() + CONFIG_SIZE + FRAME_SIZE);
        raw.extend_from_slice(MOCK_MAGIC);
        raw.extend_from_slice(&self.config);
        raw.extend_from_slice(&self.custom);
        let _ = fs::write(p, raw);
    }

    fn slice_ok(&self, offset: usize, len: usize) -> bool {
        offset + len <= self.config.len()
    }
}

fn mock_state_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(base.join("gk630k-rgb").join("mock.bin"))
}

impl Transport for MockTransport {
    fn describe(&self) -> String {
        "mock://gk630k".to_string()
    }

    fn is_mock(&self) -> bool {
        true
    }

    fn query(
        &mut self,
        cmd: u8,
        offset: u16,
        data: &[u8],
        size: Option<u8>,
        _timeout: Duration,
    ) -> Result<[u8; PACKET_SIZE], String> {
        let off = offset as usize;
        let size = size.unwrap_or(data.len() as u8) as usize;
        let mut reply_data: Vec<u8> = Vec::new();
        let mut size_out = data.len() as u8;

        match cmd {
            CMD_BEGIN_CONFIG | CMD_END_CONFIG | CMD_END_FRAME => {}
            CMD_READ_CONFIG => {
                if !self.slice_ok(off, size) {
                    return Err("mock: config read out of range".into());
                }
                reply_data.extend_from_slice(&self.config[off..off + size]);
                size_out = size as u8;
            }
            CMD_WRITE_CONFIG => {
                if off + data.len() > CONFIG_SIZE {
                    return Err("config write would run past the profile area into the keymap".into());
                }
                self.config[off..off + data.len()].copy_from_slice(data);
                self.persist();
            }
            CMD_READ_KEYMAP => {
                reply_data = vec![0u8; size.min(PACKET_SIZE - HEADER_SIZE)];
                size_out = reply_data.len() as u8;
            }
            CMD_READ_CUSTOM_LEDS => {
                let end = (off + size).min(FRAME_SIZE);
                if off >= FRAME_SIZE {
                    return Err("mock: custom LED read out of range".into());
                }
                reply_data.extend_from_slice(&self.custom[off..end]);
                size_out = reply_data.len() as u8;
            }
            CMD_WRITE_CUSTOM_LEDS => {
                if off + data.len() > FRAME_SIZE {
                    return Err("mock: custom LED write out of range".into());
                }
                self.custom[off..off + data.len()].copy_from_slice(data);
                self.persist();
            }
            CMD_SEND_FRAME => {
                if off + data.len() <= FRAME_SIZE {
                    self.frame[off..off + data.len()].copy_from_slice(data);
                }
                size_out = data.len() as u8;
            }
            _ => return Err(format!("mock: unsupported command 0x{cmd:02X}")),
        }

        Ok(build_packet(cmd, offset, &reply_data[..size_out.min(reply_data.len() as u8) as usize], Some(size_out)))
    }
}

// ---------------------------------------------------------------------------
// High-level protocol helpers (mirroring gk630k.py)
// ---------------------------------------------------------------------------

fn read_region(t: &mut dyn Transport, cmd: u8, offset: u16, len: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        let n = CHUNK_SIZE.min(len - out.len());
        let resp = t.query(cmd, offset + out.len() as u16, &[], Some(n as u8), Duration::from_millis(500))?;
        out.extend_from_slice(&resp[HEADER_SIZE..HEADER_SIZE + n]);
    }
    Ok(out)
}

fn write_region(t: &mut dyn Transport, cmd: u8, offset: u16, data: &[u8]) -> Result<(), String> {
    t.query(CMD_BEGIN_CONFIG, 0, &[], None, Duration::from_millis(500))?;
    let mut result = Ok(());
    for pos in (0..data.len()).step_by(CHUNK_SIZE) {
        let end = (pos + CHUNK_SIZE).min(data.len());
        if let Err(e) = t.query(cmd, offset + pos as u16, &data[pos..end], None, Duration::from_millis(500)) {
            result = Err(e);
            break;
        }
    }
    let end_q = t.query(CMD_END_CONFIG, 0, &[], None, Duration::from_millis(500));
    result.and(end_q.map(|_| ()))
}

fn read_config(t: &mut dyn Transport) -> Result<[u8; CONFIG_SIZE], String> {
    let raw = read_region(t, CMD_READ_CONFIG, 0, CONFIG_SIZE)?;
    let mut out = [0u8; CONFIG_SIZE];
    out.copy_from_slice(&raw);
    Ok(out)
}

fn write_custom(t: &mut dyn Transport, leds: &[u8; FRAME_SIZE]) -> Result<(), String> {
    write_region(t, CMD_WRITE_CUSTOM_LEDS, 0, leds)?;
    let back = read_region(t, CMD_READ_CUSTOM_LEDS, 0, FRAME_SIZE)?;
    if back != leds {
        return Err("custom LED read-back mismatch".into());
    }
    Ok(())
}

fn write_profile(t: &mut dyn Transport, index: usize, profile: &Profile) -> Result<(), String> {
    if index >= PROFILE_OFFSETS.len() {
        return Err("profile index must be 0..2".into());
    }
    let off = PROFILE_OFFSETS[index];
    let bytes = profile.to_bytes();
    write_region(t, CMD_WRITE_CONFIG, off as u16, &bytes)?;
    let back = read_region(t, CMD_READ_CONFIG, off as u16, LIGHTING_FIELDS)?;
    if back != bytes {
        return Err("profile read-back mismatch".into());
    }
    Ok(())
}

fn write_active_profile(t: &mut dyn Transport, idx: u8) -> Result<(), String> {
    if idx > 2 {
        return Err("active profile must be 0..2".into());
    }
    write_region(t, CMD_WRITE_CONFIG, OFFSET_ACTIVE_PROFILE as u16, &[idx])?;
    let back = read_region(t, CMD_READ_CONFIG, 0, 1)?;
    if back[0] != idx {
        return Err("active profile read-back mismatch".into());
    }
    Ok(())
}

fn send_frame(t: &mut dyn Transport, frame: &[u8; FRAME_SIZE]) -> Result<(), String> {
    for pos in (0..FRAME_SIZE).step_by(CHUNK_SIZE) {
        let end = (pos + CHUNK_SIZE).min(FRAME_SIZE);
        t.query(CMD_SEND_FRAME, pos as u16, &frame[pos..end], None, Duration::from_millis(150))?;
    }
    Ok(())
}

fn end_frames(t: &mut dyn Transport) -> Result<(), String> {
    t.query(CMD_END_FRAME, 0, &[], None, Duration::from_millis(500)).map(|_| ())
}

// ---------------------------------------------------------------------------
// Worker thread
// ---------------------------------------------------------------------------

fn open_transport(force_mock: bool) -> Result<Box<dyn Transport>, String> {
    if force_mock {
        Ok(Box::new(MockTransport::load()))
    } else {
        HidrawTransport::open().map(|t| Box::new(t) as Box<dyn Transport>)
    }
}

fn announce_connected(events: &EventQueue, t: &mut dyn Transport) -> Result<(), String> {
    let config = read_config(t)?;
    let custom = read_region(t, CMD_READ_CUSTOM_LEDS, 0, FRAME_SIZE)?;
    let mut leds = [0u8; FRAME_SIZE];
    leds.copy_from_slice(&custom);
    push(
        events,
        DeviceEvent::Connected {
            path: t.describe(),
            is_mock: t.is_mock(),
            config: Box::new(config),
            custom_leds: Box::new(leds),
        },
    );
    Ok(())
}

fn worker_main(rx: Receiver<DeviceCommand>, events: EventQueue, force_mock: bool) {
    let mut transport: Option<Box<dyn Transport>> = match open_transport(force_mock) {
        Ok(mut t) => match announce_connected(&events, t.as_mut()) {
            Ok(()) => Some(t),
            Err(e) => {
                push(&events, DeviceEvent::Disconnected(e));
                None
            }
        },
        Err(e) => {
            push(&events, DeviceEvent::Disconnected(e));
            None
        }
    };
    let mut streaming: Option<ActiveEffect> = None;
    let mut running = true;

    while running {
        let timeout = match &streaming {
            Some(e) => e.next_frame.saturating_duration_since(Instant::now()).min(Duration::from_millis(10)),
            None => Duration::from_millis(50),
        };
        match rx.recv_timeout(timeout) {
            Ok(cmd) => {
                // Coalesce bursts of live per-key updates so drag painting sends
                // only the latest frame instead of one hidraw write per pixel.
                let mut first = Some(cmd);
                let mut live: Option<Box<[u8; FRAME_SIZE]>> = None;
                let mut after: Option<DeviceCommand> = None;
                if let Some(DeviceCommand::LiveCustomLeds { leds }) = first.as_ref() {
                    live = Some(leds.clone());
                    first = None;
                }
                while let Ok(queued) = rx.try_recv() {
                    match queued {
                        DeviceCommand::LiveCustomLeds { leds } => live = Some(leds),
                        other => {
                            after = Some(other);
                            break;
                        }
                    }
                }
                if let Some(c) = first {
                    running = handle_command(c, &mut transport, &mut streaming, &events);
                }
                if running {
                    if let Some(leds) = live {
                        running = handle_command(
                            DeviceCommand::LiveCustomLeds { leds },
                            &mut transport,
                            &mut streaming,
                            &events,
                        );
                    }
                }
                if running {
                    if let Some(c) = after {
                        running = handle_command(c, &mut transport, &mut streaming, &events);
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break;
            }
        }

        // Advance live frame streaming if due.
        if let Some(e) = streaming.as_mut() {
            let now = Instant::now();
            if now >= e.next_frame {
                let due_in_past = now.saturating_duration_since(e.next_frame);
                e.next_frame = if due_in_past > Duration::from_millis(250) {
                    now + FRAME_DT
                } else {
                    e.next_frame + FRAME_DT
                };
                let frame = e.render_frame();
                let send_res = match transport.as_mut() {
                    Some(t) => send_frame(t.as_mut(), &frame),
                    None => Err("disconnected".into()),
                };
                match send_res {
                    Ok(()) => {
                        e.frame_idx += 1;
                        push(&events, DeviceEvent::EffectFrame { frame: Box::new(frame) });
                        if let Some(total) = e.total_frames {
                            if e.frame_idx >= total {
                                finish_streaming(&mut transport, &mut streaming, &events, false);
                            }
                        }
                    }
                    Err(err) => {
                        push(&events, DeviceEvent::Toast(format!("Streaming stopped: {err}"), ToastLevel::Error));
                        finish_streaming(&mut transport, &mut streaming, &events, true);
                    }
                }
            }
        }
    }

    // Best-effort cleanup on exit so the keyboard leaves streaming mode.
    if streaming.is_some() {
        finish_streaming(&mut transport, &mut streaming, &events, false);
    }
    drop(transport);
}

fn finish_streaming(
    transport: &mut Option<Box<dyn Transport>>,
    streaming: &mut Option<ActiveEffect>,
    events: &EventQueue,
    error_already_reported: bool,
) {
    if streaming.take().is_none() {
        return;
    }
    if let Some(t) = transport.as_mut() {
        if let Err(e) = end_frames(t.as_mut()) {
            if !error_already_reported {
                push(events, DeviceEvent::Toast(format!("END_FRAME failed: {e}"), ToastLevel::Error));
            }
        }
    }
    push(events, DeviceEvent::EffectStopped);
}

/// Returns false to shut the worker down.
fn handle_command(
    cmd: DeviceCommand,
    transport: &mut Option<Box<dyn Transport>>,
    streaming: &mut Option<ActiveEffect>,
    events: &EventQueue,
) -> bool {
    match cmd {
        DeviceCommand::ConnectMock | DeviceCommand::ConnectHardware => {
            if streaming.is_some() {
                finish_streaming(transport, streaming, events, true);
            }
            *transport = None;
            let is_mock = matches!(cmd, DeviceCommand::ConnectMock);
            let opened: Result<Box<dyn Transport>, String> = if is_mock {
                Ok(Box::new(MockTransport::load()))
            } else {
                HidrawTransport::open().map(|t| Box::new(t) as Box<dyn Transport>)
            };
            match opened {
                Ok(mut t) => {
                    if let Err(e) = announce_connected(events, t.as_mut()) {
                        push(events, DeviceEvent::Disconnected(e));
                    } else {
                        *transport = Some(t);
                    }
                }
                Err(e) => {
                    push(events, DeviceEvent::Disconnected(e.clone()));
                    push(events, DeviceEvent::Toast(e, ToastLevel::Error));
                }
            }
        }
        DeviceCommand::Disconnect => {
            if streaming.is_some() {
                finish_streaming(transport, streaming, events, true);
            }
            *transport = None;
            push(events, DeviceEvent::Disconnected("disconnected".into()));
        }
        DeviceCommand::Shutdown => return false,

        DeviceCommand::ReadConfig => match transport.as_mut() {
            Some(t) => match read_config(t.as_mut()) {
                Ok(c) => push(events, DeviceEvent::Config(Box::new(c))),
                Err(e) => push(events, DeviceEvent::Toast(format!("Read failed: {e}"), ToastLevel::Error)),
            },
            None => push(events, DeviceEvent::Toast("Not connected".into(), ToastLevel::Error)),
        },

        DeviceCommand::WriteProfileAndActivate { index, profile } => {
            handle_write_profile(transport, events, index, profile, true);
        }

        DeviceCommand::ReadCustomLeds => match transport.as_mut() {
            Some(t) => match read_region(t.as_mut(), CMD_READ_CUSTOM_LEDS, 0, FRAME_SIZE) {
                Ok(bytes) => {
                    let mut leds = [0u8; FRAME_SIZE];
                    leds.copy_from_slice(&bytes);
                    push(events, DeviceEvent::CustomLeds(Box::new(leds)));
                }
                Err(e) => push(events, DeviceEvent::Toast(format!("Read failed: {e}"), ToastLevel::Error)),
            },
            None => push(events, DeviceEvent::Toast("Not connected".into(), ToastLevel::Error)),
        },

        DeviceCommand::WriteCustomLeds { leds, switch_active } => match transport.as_mut() {
            Some(t) => {
                let res = write_custom(t.as_mut(), &leds);
                match res {
                    Ok(()) => {
                        push(events, DeviceEvent::CustomLeds(leds.clone()));
                        let mut note = String::from("Custom per-key colors written");
                        if switch_active {
                            // Switch the active profile into "custom" mode so the
                            // per-key table is what the keyboard actually displays.
                            match set_active_mode_custom(t.as_mut()) {
                                Ok(()) => note.push_str(" and active profile set to Custom"),
                                Err(e) => {
                                    push(events, DeviceEvent::Toast(
                                        format!("Custom LEDs saved, but mode switch failed: {e}"),
                                        ToastLevel::Error,
                                    ));
                                }
                            }
                            if let Ok(c) = read_config(t.as_mut()) {
                                push(events, DeviceEvent::Config(Box::new(c)));
                            }
                        }
                        push(events, DeviceEvent::Toast(note, ToastLevel::Success));
                    }
                    Err(e) => push(events, DeviceEvent::Toast(format!("Custom write failed: {e}"), ToastLevel::Error)),
                }
            }
            None => push(events, DeviceEvent::Toast("Not connected".into(), ToastLevel::Error)),
        },

        DeviceCommand::LiveCustomLeds { leds } => match transport.as_mut() {
            Some(t) => {
                if streaming.is_some() {
                    return true;
                }
                if let Err(e) = write_custom(t.as_mut(), &leds) {
                    push(events, DeviceEvent::Toast(format!("Live custom write failed: {e}"), ToastLevel::Error));
                } else if let Ok(cfg) = read_config(t.as_mut()) {
                    let active = cfg[0].min(2) as usize;
                    if cfg[PROFILE_OFFSETS[active] + P_MODE] != MODE_CUSTOM {
                        if let Err(e) = set_active_mode_custom(t.as_mut()) {
                            push(events, DeviceEvent::Toast(format!("Custom mode switch failed: {e}"), ToastLevel::Error));
                        } else if let Ok(c) = read_config(t.as_mut()) {
                            push(events, DeviceEvent::Config(Box::new(c)));
                        }
                    }
                }
            }
            None => {}
        },

        DeviceCommand::StartEffect { kind, color, path } => match transport.as_mut() {
            None => push(events, DeviceEvent::Toast("Not connected - connect first".into(), ToastLevel::Error)),
            Some(_t) => {
                // Stop any previous stream first.
                if streaming.is_some() {
                    finish_streaming(transport, streaming, events, true);
                }
                if kind == EffectKind::BadApple {
                    let Some(p) = path else {
                        push(events, DeviceEvent::Toast("No Bad Apple file path set".into(), ToastLevel::Error));
                        return true;
                    };
                    match load_badapple(&p) {
                        Ok(bytes) => {
                            let effect = ActiveEffect::new(EffectKind::BadApple, color).with_badapple(bytes);
                            let total = effect.total_frames;
                            *streaming = Some(effect);
                            push(events, DeviceEvent::EffectStarted { kind, total_frames: total });
                        }
                        Err(e) => push(events, DeviceEvent::Toast(format!("Bad Apple: {e}"), ToastLevel::Error)),
                    }
                } else {
                    let effect = ActiveEffect::new(kind, color);
                    *streaming = Some(effect);
                    push(events, DeviceEvent::EffectStarted { kind, total_frames: None });
                }
            }
        },

        DeviceCommand::StopEffect => {
            if streaming.is_some() {
                finish_streaming(transport, streaming, events, false);
            } else if let Some(t) = transport.as_mut() {
                let _ = end_frames(t.as_mut());
            }
        }

        DeviceCommand::RestoreBackup { config, custom } => match transport.as_mut() {
            None => push(events, DeviceEvent::Toast("Not connected".into(), ToastLevel::Error)),
            Some(t) => {
                let mut messages: Vec<(String, ToastLevel)> = Vec::new();
                if let Some(path) = config {
                    match fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display())) {
                        Ok(raw) if raw.len() == CONFIG_SIZE => {
                            let mut buf = [0u8; CONFIG_SIZE];
                            buf.copy_from_slice(&raw);
                            match write_region(t.as_mut(), CMD_WRITE_CONFIG, 0, &buf) {
                                Ok(()) => {
                                    if let Ok(c) = read_config(t.as_mut()) {
                                        push(events, DeviceEvent::Config(Box::new(c)));
                                    }
                                    messages.push(("Stored lighting config restored".into(), ToastLevel::Success));
                                }
                                Err(e) => messages.push((format!("Config restore failed: {e}"), ToastLevel::Error)),
                            }
                        }
                        Ok(_) => messages.push(("backup_config.bin has an unexpected size".into(), ToastLevel::Error)),
                        Err(e) => messages.push((e, ToastLevel::Error)),
                    }
                }
                if let Some(path) = custom {
                    match fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display())) {
                        Ok(raw) if raw.len() == FRAME_SIZE => {
                            let mut buf = [0u8; FRAME_SIZE];
                            buf.copy_from_slice(&raw);
                            match write_custom(t.as_mut(), &buf) {
                                Ok(()) => {
                                    push(events, DeviceEvent::CustomLeds(Box::new(buf)));
                                    messages.push(("Custom LEDs restored".into(), ToastLevel::Success));
                                }
                                Err(e) => messages.push((format!("Custom restore failed: {e}"), ToastLevel::Error)),
                            }
                        }
                        Ok(_) => messages.push(("backup_custom.bin has an unexpected size".into(), ToastLevel::Error)),
                        Err(e) => messages.push((e, ToastLevel::Error)),
                    }
                }
                if messages.is_empty() {
                    messages.push(("No backup files available".into(), ToastLevel::Info));
                }
                for (m, l) in messages {
                    push(events, DeviceEvent::Toast(m, l));
                }
            }
        },
    }
    true
}

fn handle_write_profile(
    transport: &mut Option<Box<dyn Transport>>,
    events: &EventQueue,
    index: u8,
    profile: Profile,
    activate: bool,
) {
    match transport.as_mut() {
        Some(t) => {
            let r = write_profile(t.as_mut(), index as usize, &profile).and_then(|_| {
                if activate {
                    write_active_profile(t.as_mut(), index)
                } else {
                    Ok(())
                }
            });
            match r {
                Ok(()) => {
                    if let Ok(c) = read_config(t.as_mut()) {
                        push(events, DeviceEvent::Config(Box::new(c)));
                    }
                    push(events, DeviceEvent::ProfileWritten { index, activated: activate });
                }
                Err(e) => push(events, DeviceEvent::Toast(format!("Write failed: {e}"), ToastLevel::Error)),
            }
        }
        None => push(events, DeviceEvent::Toast("Not connected".into(), ToastLevel::Error)),
    }
}

fn set_active_mode_custom(t: &mut dyn Transport) -> Result<(), String> {
    let cfg_raw = read_region(t, CMD_READ_CONFIG, 0, 1)?;
    let active = cfg_raw[0].min(2) as usize;
    let off = PROFILE_OFFSETS[active] + P_MODE;
    write_region(t, CMD_WRITE_CONFIG, off as u16, &[MODE_CUSTOM])?;
    Ok(())
}

fn load_badapple(path: &Path) -> Result<Vec<u8>, String> {
    let raw = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if raw.len() < FRAME_SIZE {
        return Err("file is smaller than one frame".into());
    }
    let usable = raw.len() / FRAME_SIZE * FRAME_SIZE;
    Ok(raw[..usable].to_vec())
}
