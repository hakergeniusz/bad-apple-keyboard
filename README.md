# bad-apple-keyboard

[![License: GPL-2.0-or-later](https://img.shields.io/badge/License-GPL--2.0--or--later-blue.svg)](LICENSE)
[![mpv VO: LGPL-2.1-or-later](https://img.shields.io/badge/mpv%20VO-LGPL--2.1--or--later-blue.svg)](LICENSE-LGPL-2.1)

Play video on an **SPC Gear GK630K** keyboard's per-key RGB — including a
custom **`--vo=rgb-keyboard` video output for mpv**. No Windows software needed.

Reverse engineered from scratch: the board is an **Evision 3299:4E5A** device
speaking the Evision vendor HID protocol (same family as Kreo Hive 98 —
thanks to [hivectl](https://github.com/omsingh02/hivectl) for documenting it).

A native **GTK4 / libadwaita GUI controller** for the same keyboard lives in
[`gk630k-rgb/`](gk630k-rgb/) (MIT-licensed, independent Rust implementation
with profiles, per-key live editing and live effects).

## Protocol (Evision, USB 3299:4E5A, HID interface 1)

- 64-byte packets, report ID `0x04`:
  `[04, cksum_lo, cksum_hi, cmd, size, off_lo, off_hi, 00, data...]`,
  checksum = sum of bytes 3..63 mod 0xFFFF.
- Commands: `01` begin-config, `02` end-config, `05` read-config,
  `06` write-config, `07` read-keymap, `0A` read-custom-LEDs,
  `0B` write-custom-LEDs, `12` send-frame (streaming, RAM only),
  `13` end-frames. Replies echo cmd + offset.
- Matrix: slot = column * 8 + row, 128 slots × 3 bytes RGB.
- Config: byte 0 = active profile; profiles at 0x01/0x41/0x81
  (mode, brightness, speed, direction, rainbow, R, G, B).
  Modes include `0x01` wave … `0x14` custom.
- Transport is control SET_REPORT (output) + interrupt IN (replies) —
  works over plain hidraw, no driver.

## Files

- `gk630k.py` — protocol library (read/write profiles, keymap, custom LEDs,
  live frame streaming with read-back verification).
- `gk630k_layout.py` — matrix slot → physical key positions (ISO TKL).
- `play_badapple.py` — streams `data/badapple.kbd` at 30 fps.
- `tools/make_frames.py` — renders `frames.rgb` (128×64 rgb24 @30fps)
  into per-key `badapple.kbd` frames.
- `mpv-vo/vo_rgb_keyboard.c` — mpv video output: `mpv --vo=rgb-keyboard file`
  (`+vo_rgb_keyboard_map.h`, generated sampling rects).
- `mpv-vo/0001-vo-rgb-keyboard-integration.patch` — hooks the driver into
  mpv's build (meson.build + video/out/vo.c).
- `tools/build_mpv.sh` — builds mpv with the driver and writes `./mpv-bin`.
- `mpv-bin` — prebuilt mpv v0.41.0 with `--vo=rgb-keyboard`.
- `tools/` — RE notes: usbmon capture parser, descriptors, probes.
- `71-gk630k.rules` — udev rule so hidraw is user-writable.

## udev

```sh
sudo cp 71-gk630k.rules /etc/udev/rules.d/
sudo install -m 0644 71-gk630k.hwdb /etc/udev/hwdb.d/
sudo systemd-hwdb update
sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=hidraw
```

The **hwdb** part is not optional.  The GK630K firmware echoes every key
press as consumer-page usages (`0x0C05xx` press / `0x0C06xx` release) and
never sends `value 0`, so the key never releases and the input layer wedges
permanently.  Symptom: the **Super key stops working at the GNOME level**
(the overview never opens) while the focused *app* still receives the
keypress - because mutter consumes the key only when it recognises it, and
the bogus events break its press/release pairing.  The hwdb maps those 512
usages to `reserved`; libinput picks the mapping up from the device's udev
properties (`KEYBOARD_KEY_*`), so the compositor never sees them.

After installing the hwdb, replug the keyboard - the mapping is read when
the HID driver probes the device.  Without a replug you can rebind the
driver instead:

```sh
for d in 0003:3299:4E5A.0006 0003:3299:4E5A.0005; do
    echo $d | sudo tee /sys/bus/hid/drivers/hid-generic/unbind
done
for d in 0003:3299:4E5A.0005 0003:3299:4E5A.0006; do
    echo $d | sudo tee /sys/bus/hid/drivers/hid-generic/bind
done
```

## mpv VO build

`mpv-bin` is a prebuilt mpv v0.41.0 with the `rgb-keyboard` video output.
Rebuild it from this repo (patches a clean mpv checkout):

```sh
./tools/build_mpv.sh          # -> ./mpv-bin
```

Needs `meson`, `ninja`, a C compiler and mpv's build deps (ffmpeg,
libplacebo, …).  The mpv checkout lives in `~/.cache/ai-agent/mpv-src`
(override with `MPV_SRC=...`); the script clones mpv v0.41.0 if missing,
resets the tree, copies `mpv-vo/vo_rgb_keyboard.{c,map.h}` into
`video/out/`, applies the integration patch and rebuilds.

Usage:

```sh
./mpv-bin --vo=rgb-keyboard bad_apple.mkv                    # audio + keys
./mpv-bin --vo=rgb-keyboard --vo-rgb-keyboard-max-fps=60 bad_apple.mkv
./mpv-bin --vo=rgb-keyboard --vo-rgb-keyboard-brightness=0.6 bad_apple.mkv
./mpv-bin --vo=rgb-keyboard --vo-rgb-keyboard-device=/dev/hidraw1 bad_apple.mkv
```

Note: mpv removed `--vo=driver=opt=value` sub-options in 0.23, so driver
options are passed as separate global options named `--vo-<driver>-<option>`.
`--vo=rgb-keyboard=max-fps=60` is an *error*, not a shortcut.

The driver streams frames to RAM only (command `0x12`), so the stored
lighting profile is never touched.  On SIGINT/SIGTERM it sends the
end-of-frame command (`0x13`) from a signal handler, so the keyboard never
stays stuck in frame-streaming mode.

Throughput is limited by the USB round trips, not by mpv: every frame is 7
request/reply packets (56 B each, the last one 48 B), which caps the board
at ~25 fps (`--vo-rgb-keyboard-max-fps=60`); the default 30 fps cap yields
~15 fps.  Measure with `tools/bench_fps.sh`.

## Bad Apple

```sh
ffmpeg -i bad_apple.mkv -vf fps=30,scale=128:64 -pix_fmt rgb24 -f rawvideo frames.rgb
python3 tools/make_frames.py   # -> data/badapple.kbd
python3 play_badapple.py       # 30 fps stream, then returns to stored profile
```

## License

- The project's own code and docs are **GPL-2.0-or-later** — see [LICENSE](LICENSE).
- The `gk630k-rgb/` GUI app subdirectory is a separate, independent work under
  the **MIT** license — see [`gk630k-rgb/LICENSE`](gk630k-rgb/LICENSE) and
  [`gk630k-rgb/THIRD_PARTY_NOTICES.md`](gk630k-rgb/THIRD_PARTY_NOTICES.md).
  It does not include or link against `mpv-vo/`.
- The mpv video-output files in `mpv-vo/` are part of mpv and remain
  **LGPL-2.1-or-later** — see [LICENSE-LGPL-2.1](LICENSE-LGPL-2.1) and the
  header in `mpv-vo/vo_rgb_keyboard.c`.  `tools/build_mpv.sh` patches an
  upstream mpv checkout (GPL-2.0-or-later); `mpv-bin` is gitignored and is not
  distributed by this repo.
- `research/hivectl-*.py` adapt MIT-licensed material from
  [hivectl](https://github.com/omsingh02/hivectl) (Copyright (c) 2026 Om Singh).
- `data/badapple.kbd` is derived from the third-party "Bad Apple!!" video and
  is not covered by the software licenses above.

Full provenance and preserved notices: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
Earlier MIT-licensed copies remain under their original grant.
