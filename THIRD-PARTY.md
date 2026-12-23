# Other people's software

The app's own code is under the Apache License 2.0 (`LICENSE`). An installer
also carries the software below, each part under its own licence.

## ffmpeg and ffprobe

Two separate programs from the [FFmpeg project](https://ffmpeg.org), which
the app runs to read videos, take out their sound and make copies a window
can play. They are in the `ffmpeg` folder of the installed app, with their
licence texts and a `README.txt` that names the exact source and build. You
can replace them with a build of your own: put it in a folder and choose that
folder under Settings.

- **Windows and Linux:** the LGPL builds of the
  [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds) project, used
  unchanged, under the GNU Lesser General Public License version 3 or later.
  `scripts/fetch-ffmpeg.mjs` names the exact build and its checksum.
- **macOS:** built from the FFmpeg project's own source archive with nothing
  outside macOS linked in and no network support, under the GNU Lesser
  General Public License version 2.1 or later.
  `scripts/build-ffmpeg-macos.sh` names the archive, its checksum and the
  build options.

## whisper.cpp

The speech recognition engine, [whisper.cpp](https://github.com/ggml-org/whisper.cpp),
is compiled into the app. MIT licence. The speech models it uses are not in
the installer; the app downloads one when you ask it to.

## Rust and JavaScript libraries

The app is built from open-source libraries, chiefly Tauri, React and the
Rust crates named in `Cargo.lock`, with the JavaScript packages in
`pnpm-lock.yaml`. Those two files give the exact version of every one, and
each library's licence is published with it.
