# gk630k-rgb

Native **GTK4 / libadwaita** RGB control app for the **SPC Gear GK630K**
(Evision USB `3299:4E5A`) keyboard, using the reverse-engineered protocol from
the `bad-apple-keyboard` project.

The interface is built with real libadwaita widgets (`AdwApplication`,
`AdwToolbarView`, `AdwNavigationSplitView`, `AdwSidebar`, `AdwPreferencesGroup`,
`AdwActionRow`, `AdwSwitchRow`, `AdwToastOverlay`, `GtkColorDialogButton`) and
follows the system light/dark theme and accent color through `AdwStyleManager`.

## Features

- **Lighting** - three onboard profiles: mode (all 20 Evision modes), brightness,
  speed, direction, rainbow flag and color; apply to a profile or set active.
- **Per-Key Editor** - ANSI TKL layout matching the physical keyboard (drag to
  paint, right-click to erase), quick patterns, and **live keyboard updates**:
  each paint change is written to the keyboard immediately (toggleable), with
  rapid drag events coalesced by the device worker. "Write to keyboard" remains
  for an explicit save (`0x0B`).
- **Live Effects** - Plasma, Fire, Rainbow wave, Breathe, and Bad Apple streaming
  via RAM-only frame commands (`0x12` / `0x13`); stored lighting is untouched.
- **Mock keyboard** - full simulator with persisted state, so the whole app can be
  used and tested without hardware plugged in.
- **Settings** - connect hardware / mock, reload lighting from the keyboard,
  two-step restore from `backup_config.bin` / `backup_custom.bin`, color scheme
  override (System / Light / Dark).

## Running

```sh
./run.sh --mock      # simulated keyboard
./run.sh             # real keyboard via hidraw
```

Or with Cargo directly (note that `~/.local/bin/cargo` exports its own
`CARGO_TARGET_DIR`, so set it explicitly):

```sh
CARGO_TARGET_DIR=/mnt/remote-cache/rust-build-cache/gk630k-rgb cargo run -- --mock
```

Build artifacts go to `/mnt/remote-cache/rust-build-cache/gk630k-rgb` (configured in
`.cargo/config.toml`, `build.sh` and `run.sh`).

## Requirements

- GTK 4.12+ and libadwaita 1.10+ (development headers via `pkg-config`)
- Rust toolchain with the `gtk4` and `libadwaita` crates

## udev rule (real hardware without sudo)

The keyboard's vendor interface is HID interface 1 (`/dev/hidrawN`). Copy the udev
rule from bad-apple-keyboard:

```sh
sudo cp /home/hakergeniusz/Projects/bad-apple-keyboard/71-gk630k.rules /etc/udev/rules.d/
sudo udevadm control --reload
sudo udevadm trigger --subsystem-match=hidraw
```

## Safety notes

- **One writer at a time.** Do not run mpv's `--vo=rgb-keyboard` or `pause_daemon.py`
  while using this app - interleaved writes cause firmware timeouts.
- Profiles are written to onboard memory (`begin_config` / `write_config` /
  `end_config`) with read-back verification. Live effects use RAM-only streaming and
  send `END_FRAME` on stop so the keyboard returns to its stored lighting.
- Live per-key updates write the Custom LED table to onboard memory and switch the
  active profile to Custom mode if it is not already; turn off "Live keyboard
  updates" to edit without touching the keyboard until you press "Write to keyboard".
- The app never writes to `backup_config.bin` or `backup_custom.bin`.

## Flatpak

```sh
flatpak-builder --user --install --force-clean build-flatpak io.github.hakergeniusz.GK630KRGB.yaml
flatpak run io.github.hakergeniusz.GK630KRGB          # real keyboard (needs --device=all, already in manifest)
flatpak run io.github.hakergeniusz.GK630KRGB --mock   # mock keyboard
```

The manifest requests `--device=all` (hidraw access to the keyboard) and
`--filesystem=home` (so the default `badapple.kbd` and backup paths work).

## License

MIT - see [LICENSE](LICENSE). The Evision protocol constants are adapted from
the MIT-licensed hivectl research via `bad-apple-keyboard`; its notice and
notes about LGPL runtime libraries are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
