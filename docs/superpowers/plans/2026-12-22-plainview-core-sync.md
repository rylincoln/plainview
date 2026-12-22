# Plainview Core (fingerprint, decode, sync) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rust library and a small command-line harness that take a set of video files, fingerprint them, decode their audio, place every camera on one shared timeline, and save the result as a case folder, reproducing the proof of concept's offsets on the owner's four recordings.

**Architecture:** A Cargo workspace with `plainview-core` (library, no UI dependency) and `plainview-cli` (thin binary used for acceptance and debugging). The core shells out to `ffmpeg`/`ffprobe` for decoding and does all signal work itself. Sync is a port of `review.py` (envelope cross-correlation, confidence, chained offsets, windowed drift check, shared-audio grouping) extended with a per-camera clock rate.

**Tech Stack:** Rust (stable, pinned), `rustfft`/`realfft`, `sha2`, `hound`, `serde`/`serde_json`, `thiserror`, `clap`; dev: `tempfile`, `rand`. External: `ffmpeg`, `ffprobe`.

**Spec:** `docs/superpowers/specs/2026-12-22-footage-review-desktop-app-design.md` (copied into the new repo in Task 1). Proof of concept to port from: `review.py` in the owner's proof-of-concept folder (not in this repository).

**This is plan 1 of 6.** Later plans, each written when its predecessor is done: (2) Tauri shell, cases, synced viewer, playback check and fallback, built-in playback self-test; (3) transcription with model download and resume; (4) transcript correction, speaker labels, split and merge; (5) flags and exports; (6) installers and release automation.

## Global Constraints

- Work only in this repository. Never create project files in the folder that holds the owner's recordings.
- No real footage, audio, transcripts, file names or people's names from any real case in the repo, its tests, fixtures, commit messages or docs. Tests use synthetic signals only. The spec copy keeps its existing wording.
- The core never writes to, renames or moves a source video. It opens sources read-only.
- No network access anywhere in this plan's code.
- External programs are started with an argument list, never through a shell.
- Never hold more than one source file's decoded audio in memory at a time.
- Analysis sample rate 16000 Hz; envelope hop 160 samples (10 ms). These are `pub const SR: u32 = 16_000` and `pub const HOP: usize = 160` in `lib.rs`.
- Timeline rule, used everywhere: `local = (T - offset_s) * rate`, where `T = 0` is the start of the earliest camera.
- Licence Apache-2.0. The name "Plainview" appears in exactly these places: crate names, the binary name, `README.md`, `LICENSE` notice. Do not scatter it through code or messages.
- No AI attribution in commits, PR text, code or docs.
- Rust is installed through Homebrew's rustup and is not on PATH: prefix commands with `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"`.
- Commit after every task with a conventional message (`feat:`, `test:`, `chore:`).

## Review Focus

Inputs the spec implies but that are easy to miss. Each has a test in the task named.

1. **A video with no audio stream, or audio that is entirely silent**: it is placed with quality `NoAudio` at offset 0 and never produces a confident offset or a crash. (Task 6, Task 8)
2. **Two source files with the same file name in different folders** (agencies reuse names): they get distinct ids and their derived files do not overwrite each other. (Task 7)
3. **Recordings that do not overlap or are unrelated**: quality is `Low`, not a confident wrong offset. (Task 4, Task 6)
4. **Paths with spaces, apostrophes and non-ASCII characters**: probing and decoding work. (Task 2)
5. **A run interrupted mid-decode**: the next run does not trust a partial audio file. (Task 8)

## File Structure

```
~/Documents/plainview/
  Cargo.toml                    workspace
  rust-toolchain.toml           channel = "1.100"
  LICENSE  README.md  .gitignore
  .github/workflows/ci.yml      cargo test on ubuntu, macos, windows (installs ffmpeg)
  docs/superpowers/specs/…      the spec
  docs/superpowers/plans/…      this plan
  crates/core/
    src/lib.rs                  constants, re-exports
    src/error.rs                Error, Result
    src/fingerprint.rs          SHA-256 of a file
    src/media.rs                locate tools, probe, decode to mono
    src/envelope.rs             frame RMS, envelope, loudness strip
    src/correlate.rs            pair lag, windowed lags, same-audio test
    src/drift.rs                robust line fit over windowed lags
    src/sync.rs                 chain placements, group tracks
    src/case.rs                 case model, ids, case.json read/write
    src/wav.rs                  16 kHz mono WAV read/write
    src/pipeline.rs             import_and_sync, resumable
    tests/common/mod.rs         synthetic envelopes, audio and media
    tests/*.rs                  one integration test file per module
  crates/cli/src/main.rs        plainview-cli
```

---

### Task 1: Repository scaffold and file fingerprint

**Files:**
- Create: everything at the top level of the tree above, `crates/core/src/{lib.rs,error.rs,fingerprint.rs}`, `crates/core/tests/fingerprint.rs`

**Interfaces:**
- Produces: `plainview_core::{Error, Result, SR, HOP}`; `fingerprint::sha256_file(path: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<String>` (lowercase hex; `progress(bytes_done, bytes_total)`).
- `Error` is a `thiserror` enum with at least: `Io { path: PathBuf, source: std::io::Error }`, `ToolMissing(&'static str)`, `ToolFailed { tool: &'static str, detail: String }`, `BadCase(String)`, `NoSources`.

- [ ] **Step 1:** `git init ~/Documents/plainview`; create the workspace, `rust-toolchain.toml`, Apache-2.0 `LICENSE`, a ten-line `README.md` (what it is, "early development", how to run tests), and copy the spec and this plan into `docs/superpowers/`.
- [ ] **Step 2:** `.gitignore` must contain `target/`, and, as a guard against committing evidence: `*.mp4 *.mov *.mkv *.avi *.wav *.m4a *.mp3` each on its own line.
- [ ] **Step 3:** `ci.yml`: matrix `ubuntu-latest, macos-latest, windows-latest`; install ffmpeg (`apt-get`, `brew`, `choco`); `cargo test --workspace`. Do not create a GitHub remote or push; that is the owner's step.
- [ ] **Step 4: Write the failing tests** in `tests/fingerprint.rs`:

```rust
#[test] fn known_digest() {
    // file containing b"abc"
    assert_eq!(sha256_file(&p, &mut |_, _| {}).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}
#[test] fn reports_progress_to_total() { /* 3 MiB file: last call is (total, total), calls are non-decreasing */ }
#[test] fn missing_file_is_io_error_with_path() { /* matches Error::Io { path, .. } with the path given */ }
```
- [ ] **Step 5:** Run `cargo test -p plainview-core --test fingerprint`; expect compile failure.
- [ ] **Step 6:** Implement `sha256_file`, reading in 1 MiB chunks with the file opened read-only.
- [ ] **Step 7:** Run the tests; expect 3 passed.
- [ ] **Step 8:** Commit `chore: scaffold workspace and add file fingerprint`.

### Task 2: Media tools (locate, probe, decode)

**Files:**
- Create: `crates/core/src/media.rs`, `crates/core/tests/media.rs`, `crates/core/tests/common/mod.rs`

**Interfaces:**
- Produces:
  - `media::Tools { pub ffmpeg: PathBuf, pub ffprobe: PathBuf }`; `Tools::locate(dir: Option<&Path>) -> Result<Tools>` (looks in `dir` first, then PATH; `Error::ToolMissing("ffmpeg" | "ffprobe")`).
  - `media::Probe { pub duration_s: f64, pub width: u32, pub height: u32, pub has_audio: bool }`; `media::probe(tools: &Tools, path: &Path) -> Result<Probe>`.
  - `media::ChannelChoice { Mixed, LeftOnly, RightOnly }` (serde, snake_case).
  - `media::Decoded { pub samples: Vec<i16>, pub channel: ChannelChoice }`; `media::decode_mono(tools: &Tools, path: &Path) -> Result<Decoded>` at `SR`.
- Test support in `tests/common/mod.rs`: `make_media(dir: &Path, name: &str, spec: MediaSpec) -> PathBuf` where `MediaSpec { seconds: f64, audio: AudioKind }` and `AudioKind { Noise, LeftOnlyNoise, RightOnlyNoise, None }`. It runs ffmpeg with `lavfi` sources (`testsrc=size=160x120:rate=10`, `anoisesrc`, `pan` for one-sided audio) and encoders `-c:v mpeg4 -c:a aac`, which exist in LGPL builds.

- [ ] **Step 1: Write the failing tests** in `tests/media.rs`:

```rust
#[test] fn probe_reports_size_duration_audio() { // 3 s Noise clip
    assert!((p.duration_s - 3.0).abs() < 0.2); assert_eq!((p.width, p.height), (160, 120)); assert!(p.has_audio); }
#[test] fn probe_no_audio() { assert!(!p.has_audio); }
#[test] fn decode_length_matches_duration() { assert!((d.samples.len() as f64 / 16000.0 - 3.0).abs() < 0.2); assert_eq!(d.channel, ChannelChoice::Mixed); }
#[test] fn decode_keeps_live_channel() { // RightOnlyNoise
    assert_eq!(d.channel, ChannelChoice::RightOnly); assert!(rms(&d.samples) > 100.0); }
#[test] fn decode_no_audio_is_empty() { assert!(d.samples.is_empty()); }
#[test] fn odd_path() { // name "sp ace's ünï.mp4" inside a dir named "dir with space"
    probe and decode both succeed }
#[test] fn locate_missing_dir_falls_back_to_path() { }
#[test] fn not_a_video_is_tool_failed() { // a text file renamed .mp4 -> Error::ToolFailed { tool: "ffprobe", .. } }
```
- [ ] **Step 2:** Run; expect compile failure.
- [ ] **Step 3:** Implement. `probe` uses `ffprobe -v error -show_entries format=duration:stream=codec_type,width,height -of json`. `decode_mono` runs `ffmpeg -v error -i <path> -vn -ac 2 -ar 16000 -f s16le -` and applies the rule from `review.py`'s `decode_mono`: sample every 7th frame for each channel's RMS (add `1e-9`), `ratio_db = 20*log10(rms_l/rms_r)`; above `20` keep left, below `-20` keep right, otherwise average the two channels with integer floor division. A file with no audio stream returns empty samples and `Mixed` without running ffmpeg.
- [ ] **Step 4:** Run; expect 8 passed.
- [ ] **Step 5:** Commit `feat: locate ffmpeg, probe and decode audio`.

### Task 3: Envelope and loudness strip

**Files:**
- Create: `crates/core/src/envelope.rs`, `crates/core/tests/envelope.rs`

**Interfaces:**
- Produces: `envelope::frame_rms(x: &[i16], hop: usize) -> Vec<f32>`; `envelope::envelope(x: &[i16]) -> Vec<f32>`; `envelope::loudness_strip(x: &[i16]) -> String`.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn frame_rms_of_constant() { assert_eq!(frame_rms(&[1000; 480], 160), vec![1000.0; 3]); }
#[test] fn frame_rms_drops_partial_frame() { assert_eq!(frame_rms(&[5; 170], 160).len(), 1); }
#[test] fn envelope_is_standardised() { // 60 s of seeded noise with a 5 s loud burst
    let e = envelope(&x); assert_eq!(e.len(), x.len() / 160);
    assert!(mean(&e).abs() < 1e-3); assert!((std(&e) - 1.0).abs() < 1e-3); }
#[test] fn envelope_of_silence_is_finite() { assert!(envelope(&[0; 16000]).iter().all(|v| v.is_finite())); }
#[test] fn loudness_strip_one_digit_per_second() { // 10 s: 5 s quiet then 5 s loud
    let s = loudness_strip(&x); assert_eq!(s.len(), 10); assert!(s[..5] < s[5..]); assert!(s.bytes().all(|b| b.is_ascii_digit())); }
#[test] fn empty_input() { assert!(envelope(&[]).is_empty()); assert_eq!(loudness_strip(&[]), ""); }
```
- [ ] **Step 2:** Run; expect compile failure.
- [ ] **Step 3:** Implement as in `review.py`: `envelope` is `log10(frame_rms(x, HOP) + 1)`, minus a 200-sample centred moving average with nearest-edge padding, then `(e - mean) / (std + 1e-9)`. `loudness_strip` is `20*log10(frame_rms(x, SR) + 1)` scaled between its 5th and 99.5th percentiles, clipped to 0..1, each value written as `round(v * 9)`.
- [ ] **Step 4:** Run; expect 6 passed.
- [ ] **Step 5:** Commit `feat: audio envelope and loudness strip`.

### Task 4: Correlation

**Files:**
- Create: `crates/core/src/correlate.rs`, `crates/core/tests/correlate.rs`; extend `tests/common/mod.rs`

**Interfaces:**
- Produces:
  - `correlate::Lag { pub hops: i64, pub z: f64 }`; `correlate::pair_lag(a: &[f32], b: &[f32]) -> Lag`. **Sign rule:** `a[n + hops]` lines up with `b[n]`, so a positive value means `b` started that many hops after `a`.
  - `correlate::DriftWindow { pub at_s: f64, pub lag_s: f64, pub z: f64 }` (serde); `correlate::window_lags(a: &[f32], b: &[f32], lag_hops: i64) -> Vec<DriftWindow>` with window 60 000 hops and pad 500 hops.
  - `correlate::same_audio(xa: &[i16], xb: &[i16], lag_hops: i64) -> f64` (1.0 means the same recording).
- Test support: `scene(seed: u64, hops: usize) -> Vec<f32>` (seeded Gaussian noise smoothed over 5 samples, standardised); `view(scene: &[f32], start: usize, len: usize, noise_seed: u64, noise: f32) -> Vec<f32>` (slice plus independent noise, re-standardised); `stretched(e: &[f32], rate: f64) -> Vec<f32>` (linear resample so output sample `n` reads input position `n * rate`).

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn finds_known_lag() { let s = scene(1, 240_000);
    let l = pair_lag(&view(&s, 0, 240_000, 2, 0.5), &view(&s, 9_063, 200_000, 3, 0.5));
    assert_eq!(l.hops, 9_063); assert!(l.z > 20.0); }
#[test] fn negative_lag_when_b_starts_first() { /* swap arguments: hops == -9_063 */ }
#[test] fn unrelated_audio_scores_low() { assert!(pair_lag(&scene(1, 240_000), &scene(99, 240_000)).z < 12.0); }
#[test] fn non_overlapping_views_score_low() { /* view(0..100_000) vs view(140_000..240_000): z < 12.0 */ }
#[test] fn window_lags_steady() { /* same pair as finds_known_lag: every lag_s within 0.011 of 90.63, at least 3 windows */ }
#[test] fn window_lags_short_input_is_empty() { /* b of 30_000 hops -> empty, no panic */ }
#[test] fn same_audio_identical() { /* 60 s seeded i16 noise against itself at lag 0: > 0.99 */ }
#[test] fn same_audio_different() { /* two different seeds: < 0.2 */ }
#[test] fn same_audio_too_short_is_zero() { /* 0.5 s inputs: == 0.0 */ }
#[test] fn empty_inputs() { let l = pair_lag(&[], &[]); assert_eq!(l.hops, 0); assert_eq!(l.z, 0.0); }
```
- [ ] **Step 2:** Run; expect compile failure.
- [ ] **Step 3:** Implement with a real FFT cross-correlation (zero-pad to the next power of two at least `len(a) + len(b) - 1`). `z` is the robust score from `review.py`'s `robust_z`: `(peak - median) / (1.4826 * MAD + 1e-9)`. `window_lags` and `same_audio` follow `review.py` line for line, including `same_audio` preferring the 30 s window starting 600 s in and falling back to the start when the recordings are shorter.
- [ ] **Step 4:** Run; expect 10 passed.
- [ ] **Step 5:** Commit `feat: envelope cross-correlation and same-audio test`.

### Task 5: Drift fit

**Files:**
- Create: `crates/core/src/drift.rs`, `crates/core/tests/drift.rs`

**Interfaces:**
- Consumes: `correlate::DriftWindow`.
- Produces: `drift::DriftStatus { Steady, Fitted, Unstable, TooShort }` (serde, snake_case); `drift::DriftFit { pub status: DriftStatus, pub slope: f64, pub intercept_s: f64 }`; `drift::fit(windows: &[DriftWindow], duration_s: f64) -> DriftFit`. `slope` is seconds of lag change per second of `b`'s local time; `intercept_s` is the lag at local time 0.

- [ ] **Step 1: Write the failing tests** (windows built by hand; `w(at, lag)` has `z = 50`):

```rust
#[test] fn fewer_than_three_windows_is_too_short() { assert_eq!(fit(&[w(0.,1.), w(600.,1.)], 1500.).status, TooShort); }
#[test] fn flat_is_steady() { /* five windows all 0.67 -> Steady, slope == 0.0, intercept_s == 0.67 */ }
#[test] fn linear_is_fitted() { // the proof of concept's shape: -90.60 falling 0.01 per 600 s over six windows
    let f = fit(&ws, 4900.); assert_eq!(f.status, Fitted);
    assert!((f.slope + 0.01 / 600.0).abs() < 2e-6); assert!((f.intercept_s + 90.60).abs() < 0.011); }
#[test] fn one_wild_window_is_ignored() { /* the same six plus w(3600., -95.21): still Fitted with the same slope */ }
#[test] fn tiny_drift_is_steady() { /* total change over duration under 0.02 s -> Steady, slope == 0.0 */ }
#[test] fn scattered_is_unstable() { /* lags 0.1, 2.4, -1.7, 3.3, 0.9 -> Unstable, slope == 0.0 */ }
#[test] fn low_confidence_windows_are_not_used() { /* windows with z < 6.0 are excluded before fitting */ }
```
- [ ] **Step 2:** Run; expect compile failure.
- [ ] **Step 3:** Implement this algorithm (the tests do not fully determine it):
  1. Drop windows with `z < 6.0`. Fewer than 3 left: `TooShort`, `slope = 0`, `intercept_s` = median lag of what is left (or 0).
  2. Theil–Sen line: slope is the median of all pairwise slopes; intercept is the median of `lag - slope * at`.
  3. Inliers are windows within `0.25` s of that line. If inliers are fewer than 3 or fewer than 60% of the windows from step 1: `Unstable`, `slope = 0`, `intercept_s` = median lag.
  4. Refit on inliers only. If any inlier is more than `0.05` s from the refit line: `Unstable` as above.
  5. If `|slope * duration_s| < 0.02`: `Steady`, `slope = 0`, `intercept_s` = median inlier lag. Otherwise `Fitted`.
- [ ] **Step 4:** Run; expect 7 passed.
- [ ] **Step 5:** Commit `feat: robust drift fit`.

### Task 6: Sync solve and track grouping

**Files:**
- Create: `crates/core/src/sync.rs`, `crates/core/tests/sync.rs`

**Interfaces:**
- Consumes: `correlate::{pair_lag, window_lags, same_audio, DriftWindow}`, `drift::{fit, DriftStatus}`, `media::ChannelChoice`.
- Produces:

```rust
pub const LOW_CONFIDENCE_Z: f64 = 12.0;
pub enum SyncQuality { Good, Low, NoAudio, Manual }                    // serde snake_case
pub struct SyncInput<'a> { pub id: &'a str, pub envelope: &'a [f32], pub duration_s: f64 }
pub struct Placement { pub source_id: String, pub offset_s: f64, pub rate: f64,
    pub synced_via: Option<String>, pub confidence_z: Option<f64>, pub quality: SyncQuality,
    pub drift: Vec<DriftWindow>, pub drift_status: DriftStatus, pub track_id: String }
impl Placement { pub fn local_at(&self, t: f64) -> f64; pub fn timeline_at(&self, local: f64) -> f64; }
pub struct Track { pub id: String, pub source_ids: Vec<String>, pub offset_s: f64, pub rate: f64, pub loudness: String }
pub struct SyncResult { pub reference_id: String, pub placements: Vec<Placement>, pub tracks: Vec<Track> }
pub fn solve(inputs: &[SyncInput]) -> Vec<Placement>;                  // track_id = own id
pub fn group_tracks(placements: &mut [Placement], same: &dyn Fn(&str, &str, i64) -> f64,
                    loudness: &dyn Fn(&str) -> String) -> Vec<Track>;
```
  `same(a_id, b_id, lag_hops)` is the caller's hook onto `correlate::same_audio`, so this module never touches audio files.

- [ ] **Step 1: Write the failing tests** (scenes of 360 000 hops, i.e. 60 min):

```rust
#[test] fn three_cameras_known_offsets() { // views starting at hops 0, 2, 9_063 of one scene
    // offsets 0.00, 0.02, 90.63 (each within 0.011); all Good; rate 1.0; exactly one synced_via == None
}
#[test] fn earliest_camera_is_zero_even_if_not_reference() { /* inputs ordered so the first starts latest: min offset == 0.0 */ }
#[test] fn drifting_camera_gets_rate() { // b = stretched(view(...), 1.00005)
    // b's clock runs slow against a's: a_local = b_local * 1.00005 + lag, so b's rate is 1 / 1.00005
    assert_eq!(p.drift_status, DriftStatus::Fitted); assert!((p.rate - 1.0 / 1.00005).abs() < 2e-5);
    // and the mapping holds late in the recording:
    assert!((p.local_at(a.timeline_at(3000.0)) - expected_b_local).abs() < 0.05); }
#[test] fn local_and_timeline_are_inverse() { /* timeline_at(local_at(t)) == t within 1e-9 for rate 1.00005, offset 90.63 */ }
#[test] fn unrelated_camera_is_low() { /* a view of a different scene: quality == Low, confidence_z < 12.0 */ }
#[test] fn empty_envelope_is_no_audio() { /* quality == NoAudio, offset_s == 0.0, rate == 1.0, synced_via == None, confidence_z == None */ }
#[test] fn single_input() { /* one placement, offset 0.0, Good */ }
#[test] fn no_inputs() { assert!(solve(&[]).is_empty()); }
#[test] fn twins_share_a_track() { // same returns 0.97 for ("a","b"), 0.1 otherwise
    // tracks.len() == 2; tracks[0].source_ids == ["a","b"]; both placements have track_id "a"; track offset/rate copy a's
}
```
- [ ] **Step 2:** Run; expect compile failure.
- [ ] **Step 3:** Implement `solve`:
  1. Inputs with an empty envelope become `NoAudio` placements and take no part in the rest.
  2. Reference is the first remaining input. Measure `pair_lag` for every pair; store both directions (negate hops).
  3. Chain as `review.py` does: repeatedly add the unplaced camera with the highest `z` link to any placed camera.
  4. For each link `a -> b` with lag `L` hops: `windows = window_lags(env_a, env_b, L)`, `f = drift::fit(&windows, duration_b)`. If `f.status == Fitted`: `rate_b = rate_a / (1.0 + f.slope)` and `start_b = start_a + f.intercept_s / rate_a`. Otherwise `rate_b = rate_a` and `start_b = start_a + (L as f64 * 0.01) / rate_a`. The reference has `start = 0`, `rate = 1`.
  5. Subtract the smallest start from all starts to get `offset_s`. Round offsets to 3 decimals.
  6. `quality = Low` when the link's `z < LOW_CONFIDENCE_Z`, else `Good`.
  7. `local_at(t) = (t - offset_s) * rate`; `timeline_at(local) = local / rate + offset_s`.
- [ ] **Step 4:** Implement `group_tracks` as in `review.py`: walk placements in order; a placement joins the first existing track whose first member returns `same(..) > 0.9` at the lag implied by the two offsets (in hops, rounded); otherwise it starts a track. `NoAudio` placements each get their own track with an empty loudness string.
- [ ] **Step 5:** Run; expect 9 passed.
- [ ] **Step 6:** Commit `feat: solve camera placements and group shared audio`.

### Task 7: Case model and storage

**Files:**
- Create: `crates/core/src/case.rs`, `crates/core/src/wav.rs`, `crates/core/tests/case.rs`

**Interfaces:**
- Consumes: `sync::{SyncResult, SyncQuality}`, `media::ChannelChoice`.
- Produces:

```rust
pub struct SourceFile { pub id: String, pub path: PathBuf, pub file_name: String, pub size_bytes: u64,
    pub modified_unix: i64, pub sha256: String, pub duration_s: f64, pub width: u32, pub height: u32,
    pub has_audio: bool, pub channel: ChannelChoice }
pub struct LogEntry { pub at: String /* RFC 3339 UTC */, pub app_version: String, pub action: String, pub detail: String }
pub struct Case { pub schema_version: u32 /* 1 */, pub name: String, pub created: String,
    pub sources: Vec<SourceFile>, pub sync: Option<SyncResult>,
    pub manual_offsets: BTreeMap<String, f64> /* seconds after the first source's start; may be negative */,
    pub log: Vec<LogEntry> }
impl Case {
    pub fn create(dir: &Path, name: &str) -> Result<Case>;     // Error::BadCase if case.json already exists
    pub fn open(dir: &Path) -> Result<Case>;                   // Error::BadCase on bad JSON or schema_version != 1
    pub fn save(&self, dir: &Path) -> Result<()>;              // write case.json.tmp then rename
    pub fn new_source_id(&self, path: &Path) -> String;
    pub fn remove_source(&mut self, id: &str) -> bool;         // also clears sync and that id's manual offset
    pub fn set_manual_offset(&mut self, id: &str, offset_s: f64) -> Result<()>;  // BadCase for an unknown id
    pub fn audio_path(dir: &Path, source_id: &str) -> PathBuf; // <dir>/derived/audio/<id>.wav
}
pub fn wav::write(path: &Path, samples: &[i16]) -> Result<()>;  // writes <path>.part then renames
pub fn wav::read(path: &Path) -> Result<Vec<i16>>;              // BadCase unless 16 kHz, mono, 16-bit
```
  All structs derive `Serialize, Deserialize, Clone, Debug, PartialEq`. `new_source_id` lower-cases the file stem, replaces every run of characters outside `[a-z0-9]` with `-`, trims `-`, uses `source` if nothing is left, and appends `-2`, `-3`, … until unused in this case.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn create_save_open_round_trip() { /* equal after reopen; case.json exists; no case.json.tmp left */ }
#[test] fn create_twice_fails() { /* Error::BadCase */ }
#[test] fn open_rejects_future_schema() { /* schema_version 2 -> BadCase mentioning the version */ }
#[test] fn open_rejects_garbage() { /* "not json" -> BadCase */ }
#[test] fn ids_are_slugs() { assert_eq!(c.new_source_id(Path::new("/x/Front Cam (1).MP4")), "front-cam-1"); }
#[test] fn same_name_different_folder_gets_distinct_ids() { // add /a/video.mp4 then ask for /b/video.mp4
    assert_eq!(id2, "video-2"); assert_ne!(Case::audio_path(d, "video"), Case::audio_path(d, "video-2")); }
#[test] fn unnameable_stem() { assert_eq!(c.new_source_id(Path::new("/x/你好.mp4")), "source"); }
#[test] fn remove_clears_sync_and_manual() { }
#[test] fn manual_offset_unknown_id() { /* BadCase */ }
#[test] fn wav_round_trip() { /* samples equal; no .part file left */ }
#[test] fn wav_wrong_format_rejected() { /* a 44.1 kHz stereo file written with hound -> BadCase */ }
#[test] fn case_json_is_pretty_and_stable() { /* saving twice yields identical bytes; file ends with a newline */ }
```
- [ ] **Step 2:** Run; expect compile failure.
- [ ] **Step 3:** Implement. `app_version` in log entries is `env!("CARGO_PKG_VERSION")`.
- [ ] **Step 4:** Run; expect 12 passed.
- [ ] **Step 5:** Commit `feat: case model and storage`.

### Task 8: Pipeline

**Files:**
- Create: `crates/core/src/pipeline.rs`, `crates/core/tests/pipeline.rs`

**Interfaces:**
- Consumes: everything above.
- Produces:

```rust
pub enum Stage { Fingerprint, Decode, Sync }
pub struct Progress<'a> { pub stage: Stage, pub source_id: Option<&'a str>, pub done: u64, pub total: u64 }
pub fn import_and_sync(case_dir: &Path, add: &[PathBuf], tools: &Tools,
                       progress: &mut dyn FnMut(Progress)) -> Result<Case>;
```
  Behaviour: opens the case (creating it, named after the folder, if `case.json` is absent); adds each path in `add` not already present (same canonical path); returns `Error::NoSources` if the case then has none. Calling it again with an empty `add` is how a run is resumed or re-synced.

- [ ] **Step 1: Write the failing tests** (media from `make_media`; build three 90 s clips cut from one 120 s noise track at starts 0 s, 0.5 s and 20 s by giving `make_media` an input WAV, which needs a small extension to the helper: `AudioKind::FromWav(PathBuf, start_s)`):

```rust
#[test] fn syncs_three_clips() { // offsets 0.0, 0.5, 20.0 within 0.03; all Good; sha256 of each source is 64 hex chars
}
#[test] fn sources_are_untouched() { /* size, mtime and sha256 of every input identical before and after */ }
#[test] fn second_run_does_no_work() { // collect progress stages on a second call with add = []
    assert!(stages.is_empty()); /* and case.json bytes unchanged */ }
#[test] fn adding_a_clip_later_resyncs() { /* run with two, then add the third: three placements, earlier ids unchanged */ }
#[test] fn partial_audio_is_redone() { // create derived/audio/<id>.wav.part and delete the .wav, then rerun
    /* Decode stage reported for that id; .part gone; result equal to a clean run */ }
#[test] fn silent_and_audioless_clips() { // one normal clip, one AudioKind::None, one all-zero audio
    /* the two are NoAudio at offset 0.0; the normal one is Good; no error */ }
#[test] fn twin_audio_is_grouped_and_extra_wav_removed() { // two clips cut at the same start from the same WAV
    /* tracks.len() == 1; only the first member's wav remains */ }
#[test] fn manual_offset_survives_resync() { // set_manual_offset(id, 12.5), save, rerun
    /* the first source starts earliest here, so that placement has offset_s == 12.5; quality Manual, rate 1.0 */ }
#[test] fn no_sources_is_error() { /* Error::NoSources */ }
#[test] fn changed_source_is_refingerprinted() { /* rewrite a source with different content: sha256 changes, log gains an entry with action "source_changed" */ }
```
- [ ] **Step 2:** Run; expect compile failure.
- [ ] **Step 3:** Implement, in this order, saving `case.json` after each stage:
  1. **Fingerprint** each source whose `size_bytes` or `modified_unix` differs from the file on disk, or that has no `sha256`. A changed file also loses its audio file and clears `sync`.
  2. **Decode** each source with `has_audio` and no `.wav` at `Case::audio_path` (a leftover `.part` is deleted first). Compute its envelope while the samples are in memory, then drop the samples. Treat decoded audio whose overall RMS is below `1.0` as no audio: empty envelope. Envelopes for sources decoded on an earlier run are recomputed from their WAV, one at a time.
  3. **Sync** when `sync` is `None`: `solve`, then `group_tracks` with `same` reading two 30 s-capable WAVs on demand and `loudness` reading one. Delete the WAV of every source that is not the first member of its track. Then apply `manual_offsets`: such a placement starts the stored number of seconds after the first source's start, with `rate = 1.0` and `quality = Manual`; then the timeline zero is recomputed across all placements so the earliest is 0.
  4. Append one `LogEntry` per stage that did work (`action`: `fingerprint`, `decode`, `sync`, `source_changed`).
- [ ] **Step 4:** Run `cargo test -p plainview-core`; expect every test in the crate to pass.
- [ ] **Step 5:** Commit `feat: resumable import and sync pipeline`.

### Task 9: Command-line harness and acceptance against the proof of concept

**Files:**
- Create: `crates/cli/Cargo.toml`, `crates/cli/src/main.rs`, `crates/cli/tests/cli.rs`

**Interfaces:**
- Consumes: `pipeline::import_and_sync`, `Case`, `Tools`.
- Produces: binary `plainview-cli` with two subcommands:
  - `sync --case <dir> [--ffmpeg-dir <dir>] <video>...` prints one line per source: file name, `offset_s` (3 decimals), `rate` (6 decimals), `synced_via`, `confidence_z`, quality, drift status, track id. Exit 0 on success, 1 with the error message on failure.
  - `compare --case <dir> --reference <sync.json> [--tolerance <seconds, default 0.05>]` reads a proof-of-concept `sync.json` (`cameras[].file`, `cameras[].offset`), matches cameras by file name, prints each difference, exits 0 only if every camera is matched and within tolerance.

- [ ] **Step 1: Write the failing tests** in `tests/cli.rs` using `make_media` clips and `assert_cmd`-style process runs:

```rust
#[test] fn sync_prints_a_line_per_source_and_exits_zero() { }
#[test] fn compare_passes_within_tolerance() { /* reference JSON written by the test with offsets 0.0 and 20.0 */ }
#[test] fn compare_fails_outside_tolerance() { /* reference offset 21.0 -> exit code 1, output names the file */ }
#[test] fn compare_fails_on_unmatched_camera() { /* reference lists a file the case lacks -> exit code 1 */ }
#[test] fn missing_video_exits_one_with_path() { }
```
- [ ] **Step 2:** Run; expect compile failure.
- [ ] **Step 3:** Implement with `clap` derive.
- [ ] **Step 4:** Run `cargo test --workspace`; expect all passing.
- [ ] **Step 5: Acceptance on the owner's recordings (local only, nothing committed).** Use a case folder outside both the repo and the recordings folder:

```bash
cargo run --release -p plainview-cli -- sync --case <case-folder> <recordings-folder>/*.mp4
cargo run --release -p plainview-cli -- compare --case <case-folder> \
  --reference <proof-of-concept-folder>/out/sync.json
```
  Expected: `compare` exits 0. Offsets within 0.05 s of 90.63 (first body cam), 0.02 (dash cam), 0.00 (in-car cam), 91.30 (second body cam). The dash cam and in-car cam share one track. The dash cam's drift status is `fitted` or `steady` with `|rate - 1| < 0.0001`. Report the printed table to the owner; if `compare` fails, stop and report rather than loosening the tolerance.
- [ ] **Step 6:** Confirm `git status` shows no media files and nothing from the acceptance run, then commit `feat: command-line harness`.

---

## Amendments made during execution

Where these differ from the task text above, these are what the code does.

- **Shared tracks (Tasks 6 and 8).** A source joins a track only if the audio matches over the whole overlap, checked in consecutive 30 s chunks with every chunk above 0.9 and a chunk, or any single second within one, that is silent (RMS below 1.0) on one side only counting as different, and one recording's span covers the other's within 1.0 s at both ends. Spans use the decoded audio length, not the container duration. The covering member leads the track. Tracks are metadata only: every source with audio keeps its own WAV, and a missing one is decoded again. `group_tracks` takes a fourth hook, `duration`.
- **Hand-placed sources.** A source with a manual offset always has its own track.
- **Timeline zero.** Taken over placed sources only. A source with no audio and no manual offset stays at 0.0 and is left out, unless another source has a manual offset: then the first source is the anchor and counts as placed.
- **Quality along a chain.** A placement is rated no better than the placement it was linked through.
- **Decode (Task 2).** The decode command adds `-af aresample=async=1:first_pts=0` so that sample position is the file's own time when audio starts late or has gaps of 0.1 s or more. A decode more than 0.5 s shorter than the probed duration is logged as `audio_short`.
- **Drift fit (Task 5).** Window lags are fitted against the window centre.
- **Case storage (Task 7).** Ids from `case.json` are validated on open, ids are capped at 64 characters, temporary files do not follow symlinks, a save is parsed back before it replaces `case.json`, and stale derived audio is removed when an id is reused.
- **Sources inside the case folder** are refused.

### Known limits carried forward

- The whole-overlap match is weighted by loudness, so two recordings can still be grouped when quiet audio in one is replaced by different audio in the other, or when a mute is shorter than about 2 s and so need not fill any of the seconds checked. Both WAVs are kept either way.
- A source ffmpeg cannot decode fails the run until it is removed.
- On Windows and Linux only the automated tests have run; no real recordings.
- Gaps in audio timestamps shorter than about 0.1 s are not filled; later audio can sit up to about 0.09 s early. A lower threshold (`min_hard_comp=0.01`) was tried and withdrawn: on real recordings it cut or padded samples wherever timestamps jittered, so two copies of one recording no longer matched each other.
