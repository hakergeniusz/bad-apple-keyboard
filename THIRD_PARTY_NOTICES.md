# Third-party notices and licensing

This file supplements the root `LICENSE` (GPL-2.0-or-later) and
`LICENSE-LGPL-2.1` (LGPL-2.1-or-later).  It records where code and data in this
repository came from and which license terms still apply to them.  Relicensing
this repository does not relicense third-party work.

## 1. mpv video-output driver (`mpv-vo/`)

| Files | License |
|---|---|
| `mpv-vo/vo_rgb_keyboard.c` | LGPL-2.1-or-later (`SPDX-License-Identifier: LGPL-2.1-or-later` in the file header) |
| `mpv-vo/vo_rgb_keyboard_map.h` | LGPL-2.1-or-later (companion header, part of the same mpv video output) |
| `mpv-vo/0001-vo-rgb-keyboard-integration.patch` | LGPL-2.1-or-later / GPL-2.0-or-later: a patch against mpv's build files |

These files are part of mpv (https://github.com/mpv-player/mpv).  The driver's
own header states: *"This file is part of mpv. Licensed under LGPL-2.1-or-later,
like mpv."*  The complete LGPL-2.1 text is in `LICENSE-LGPL-2.1`.  Their
headers and notices are preserved; the GPL-2.0-or-later relicensing of the
rest of this repository does not change their license.

`tools/build_mpv.sh` copies these files into a clean mpv v0.41.0 checkout and
applies the integration patch.  mpv itself is licensed GPL-2.0-or-later (or
later); see https://github.com/mpv-player/mpv/blob/master/LICENSE.

The resulting `./mpv-bin` is **gitignored and is not distributed by this
repository**.  If you distribute a binary built with this driver, you must
comply with mpv's GPL-2.0-or-later terms (license text, source offer, and the
licenses of bundled libraries such as FFmpeg and libplacebo).  Building locally
for personal use does not trigger those distribution obligations.

## 2. hivectl research notes (`research/`)

The protocol notes in `research/hivectl-*.py` document the Kreo Hive 98
(another Evision V2 keyboard) and were adapted from
https://github.com/omsingh02/hivectl, which is MIT-licensed.  Its notice is
preserved here:

> MIT License
>
> Copyright (c) 2026 Om Singh
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in
> all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

## 3. Previous MIT grant

 Earlier versions of this repository were distributed under:

> MIT License
>
> Copyright (c) 2026 hakergeniusz

That grant is not revoked: recipients of earlier copies may keep using them
under the MIT terms.  New copies and contributions are GPL-2.0-or-later (except
the LGPL-2.1-or-later files listed above).  The MIT text was retained here so
its copyright and permission notice remain available.

## 4. Sample data (`data/badapple.kbd`)

`data/badapple.kbd` is a per-key frame stream rendered from the "Bad Apple!!"
shadow-art video.  It is a **sample derived from a third-party audiovisual
work** and is not covered by this repository's software licenses.  Check the
rights to that video before redistributing the sample or publishing videos
made with it; the coding tools themselves are unaffected.

## 5. GTK4/libadwaita app (`gk630k-rgb/`)

`gk630k-rgb/` is a separate Rust implementation of a keyboard controller for
the same GK630K hardware. Its own source is licensed **MIT** (see
`gk630k-rgb/LICENSE`). It does not include, copy or link against the
LGPL-2.1-or-later mpv VO files or mpv itself; it links dynamically to the
system GTK 4 and libadwaita libraries (LGPL-2.1-or-later). Its protocol and
layout research was ported from this repository's own Python scripts
(`gk630k.py`, `gk630k_layout.py`, `plasma.py`, `fire.py`) and therefore also
carries the hivectl MIT notice; see `gk630k-rgb/THIRD_PARTY_NOTICES.md`.
