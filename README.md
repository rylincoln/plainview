# Plainview

Puts video recordings of the same event from several cameras on one shared timeline.

Status: early development.

## Running the tests

Needs Rust (the version is pinned in `rust-toolchain.toml`) and `ffmpeg`.

    cargo test --workspace

## Running the app

Needs Node, pnpm (the version is pinned in `package.json`) and, on Linux, the
WebKitGTK development packages listed in `.github/workflows/ci.yml`.

    pnpm install
    pnpm tauri dev

## Command-line harness

For acceptance checks and debugging. Add videos to a case folder, sync them and
print where each one sits (needs `ffmpeg` and `ffprobe`; `--ffmpeg-dir <dir>`
is searched before `PATH`):

    cargo run --release -p plainview-cli -- sync --case <case-dir> <video>...

Check the case's offsets against a reference JSON file, which lists
`cameras` with a `file` name and an `offset` in seconds. It exits 0 only if
every camera is matched and within the tolerance (0.05 s unless given):

    cargo run --release -p plainview-cli -- compare --case <case-dir> --reference <sync.json> [--tolerance <seconds>]
