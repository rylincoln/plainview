#!/bin/sh
# Builds the ffmpeg and ffprobe that go inside the macOS installer into
# crates/app/ffmpeg, from the FFmpeg project's own source archive, pinned by
# SHA-256. Only release builds need it.
#
# Nothing outside macOS itself is linked in, which keeps the result under the
# LGPL (version 2.1 or later), and it is built without network support. H.264
# and AAC come from the system (VideoToolbox, AudioToolbox).
#
# Needs the Xcode command line tools and, on an Intel Mac, nasm.
set -eu

VERSION=8.1.4
SHA256=8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac
# The oldest macOS the result runs on; keep it the same as
# crates/app/tauri.release.conf.json.
OLDEST=11.0

root=$(cd "$(dirname "$0")/.." && pwd)
out="$root/crates/app/ffmpeg"
work="$root/target/ffmpeg-build"
archive="$work/ffmpeg-$VERSION.tar.xz"
src="$work/ffmpeg-$VERSION"

if [ "$(uname -m)" = x86_64 ] && ! command -v nasm >/dev/null; then
  echo "nasm is needed to build ffmpeg on an Intel Mac (brew install nasm)." >&2
  exit 1
fi

mkdir -p "$work"
if [ ! -f "$archive" ]; then
  curl --fail --location --silent --show-error \
    --output "$archive.part" "https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz"
  mv "$archive.part" "$archive"
fi
found=$(shasum -a 256 "$archive" | cut -d' ' -f1)
if [ "$found" != "$SHA256" ]; then
  echo "ffmpeg-$VERSION.tar.xz is not the file expected (SHA-256 $found)." >&2
  rm -f "$archive"
  exit 1
fi

rm -rf "$src"
tar -xf "$archive" -C "$work"

# Keep this list in step with README.txt below.
set -- \
  --disable-autodetect \
  --enable-videotoolbox \
  --enable-audiotoolbox \
  --enable-zlib \
  --disable-network \
  --disable-ffplay \
  --disable-doc \
  --disable-debug \
  "--extra-cflags=-mmacosx-version-min=$OLDEST" \
  "--extra-ldflags=-mmacosx-version-min=$OLDEST"
(
  cd "$src"
  ./configure "$@"
  make -j"$(sysctl -n hw.ncpu)"
)

rm -rf "$out"
mkdir -p "$out/bin"
cp "$src/ffmpeg" "$src/ffprobe" "$out/bin/"
strip "$out/bin/ffmpeg" "$out/bin/ffprobe"
# Stripping breaks the signature the linker gave them, and Apple Silicon runs
# nothing unsigned. This is an ad hoc signature, not a developer's.
codesign --force --sign - "$out/bin/ffmpeg" "$out/bin/ffprobe"
cp "$src/COPYING.LGPLv2.1" "$out/COPYING.LGPLv2.1.txt"
cat > "$out/README.txt" <<NOTE
ffmpeg and ffprobe, from the FFmpeg project (https://ffmpeg.org).

They are separate programs that this app runs to read videos. They are
licensed under the GNU Lesser General Public License, version 2.1 or later;
see COPYING.LGPLv2.1.txt beside this file.

Source: https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz, unchanged
(SHA-256 $SHA256)
Built with: ./configure $*
NOTE
echo "ffmpeg is in $out"
