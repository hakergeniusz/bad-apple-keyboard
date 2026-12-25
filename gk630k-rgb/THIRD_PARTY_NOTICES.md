# Third-party notices

`gk630k-rgb` itself is licensed under the MIT License (see `LICENSE`).

## hivectl protocol research (MIT)

The Evision V2 protocol framing and command constants used by this app were
originally documented by the MIT-licensed [hivectl](https://github.com/omsingh02/hivectl)
project (Copyright (c) 2026 Om Singh) and adapted through the
`bad-apple-keyboard` research notes. That notice is preserved here:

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

## Runtime libraries and optional data

- GTK 4 and libadwaita are LGPL-2.1-or-later libraries linked dynamically at
  runtime (and shipped separately in the Flatpak GNOME runtime). Using them
  does not change this app's MIT license.
- The app does not bundle `badapple.kbd`, `backup_config.bin` or
  `backup_custom.bin`. When present at their default paths, `badapple.kbd` is
  read at runtime only; it is derived from the third-party "Bad Apple!!" video
  and is not covered by this app's license.
- This app is an independent Rust implementation. It does not include or link
  against the LGPL-2.1-or-later mpv video-output driver from
  `bad-apple-keyboard`.
