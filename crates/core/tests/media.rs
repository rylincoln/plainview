mod common;

use std::path::Path;

use common::{
    make_media, make_media_with_audio_hole, make_media_with_late_audio, quiet_with_bursts,
    AudioKind, MediaSpec,
};
use plainview_core::media::{decode_mono, probe, ChannelChoice, Tools};
use plainview_core::{wav, Error, SR};
use tempfile::{tempdir, TempDir};

fn tools() -> Tools {
    Tools::locate(None).expect("ffmpeg and ffprobe on PATH")
}

/// A 3 s clip; the returned directory keeps the file alive.
fn clip(audio: AudioKind) -> (TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = make_media(
        dir.path(),
        "clip.mp4",
        MediaSpec {
            seconds: 3.0,
            audio,
        },
    );
    (dir, path)
}

fn rms(x: &[i16]) -> f64 {
    let sum: f64 = x.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / x.len() as f64).sqrt()
}

#[test]
fn probe_reports_size_duration_audio() {
    let (_dir, path) = clip(AudioKind::Noise);
    let p = probe(&tools(), &path).unwrap();
    assert!((p.duration_s - 3.0).abs() < 0.2);
    assert_eq!((p.width, p.height), (160, 120));
    assert!(p.has_audio);
}

#[test]
fn probe_no_audio() {
    let (_dir, path) = clip(AudioKind::None);
    let p = probe(&tools(), &path).unwrap();
    assert!(!p.has_audio);
}

#[test]
fn decode_length_matches_duration() {
    let (_dir, path) = clip(AudioKind::Noise);
    let d = decode_mono(&tools(), &path).unwrap();
    assert!((d.samples.len() as f64 / 16000.0 - 3.0).abs() < 0.2);
    assert_eq!(d.channel, ChannelChoice::Mixed);
}

/// Checks that `path` decodes to its full length, with the first loud sample at
/// `burst_s` of the picture's time.
fn assert_burst_at(path: &Path, burst_s: f64) {
    let duration_s = probe(&tools(), path).unwrap().duration_s;
    let samples = decode_mono(&tools(), path).unwrap().samples;
    let decoded_s = samples.len() as f64 / f64::from(SR);
    assert!(
        (decoded_s - duration_s).abs() < 0.1,
        "{decoded_s} s of audio in a {duration_s} s file"
    );
    let loud = samples.iter().position(|s| s.unsigned_abs() > 10_000);
    let at_s = loud.expect("a loud burst") as f64 / f64::from(SR);
    assert!((at_s - burst_s).abs() < 0.05, "burst at {at_s} s");
}

#[test]
fn late_audio_keeps_its_place_in_the_file() {
    let dir = tempdir().unwrap();
    let audio = dir.path().join("audio.wav");
    wav::write(&audio, &quiet_with_bursts(8.0, &[5.0])).unwrap();
    let path = dir.path().join("late.mp4");
    make_media_with_late_audio(&path, 10.0, &audio, 2.0);
    assert_burst_at(&path, 7.0);
}

#[test]
fn a_hole_in_the_audio_keeps_its_length() {
    let dir = tempdir().unwrap();
    let audio = dir.path().join("audio.wav");
    wav::write(&audio, &quiet_with_bursts(10.0, &[7.0])).unwrap();
    let path = dir.path().join("hole.mkv");
    make_media_with_audio_hole(&path, 10.0, &audio, (3.0, 5.0));
    assert_burst_at(&path, 7.0);
}

#[test]
fn a_small_hole_does_not_shift_what_follows() {
    let dir = tempdir().unwrap();
    let audio = dir.path().join("audio.wav");
    let clicks_s: Vec<f64> = (0..10).map(|n| f64::from(n) + 0.5).collect();
    wav::write(&audio, &quiet_with_bursts(10.0, &clicks_s)).unwrap();
    let path = dir.path().join("small_hole.mkv");
    // The seven packets from 3.01 s to 3.07 s.
    make_media_with_audio_hole(&path, 10.0, &audio, (3.005, 3.075));

    let samples = decode_mono(&tools(), &path).unwrap().samples;
    let at = |s: f64| (s * f64::from(SR)) as usize;
    let errors_s: Vec<f64> = clicks_s
        .iter()
        .map(|&click_s| {
            let from = at(click_s - 0.3);
            let near = &samples[from..at(click_s + 0.3)];
            let loud = near.iter().position(|s| s.unsigned_abs() > 10_000);
            (from + loud.expect("a click")) as f64 / f64::from(SR) - click_s
        })
        .collect();
    assert!(errors_s.iter().all(|e| e.abs() < 0.01), "{errors_s:?}");
}

#[test]
fn decode_keeps_live_channel() {
    let (_dir, path) = clip(AudioKind::RightOnlyNoise);
    let d = decode_mono(&tools(), &path).unwrap();
    assert_eq!(d.channel, ChannelChoice::RightOnly);
    assert!(rms(&d.samples) > 100.0);

    let (_dir, path) = clip(AudioKind::LeftOnlyNoise);
    let d = decode_mono(&tools(), &path).unwrap();
    assert_eq!(d.channel, ChannelChoice::LeftOnly);
    assert!(rms(&d.samples) > 100.0);
}

#[test]
fn decode_no_audio_is_empty() {
    let (_dir, path) = clip(AudioKind::None);
    let d = decode_mono(&tools(), &path).unwrap();
    assert!(d.samples.is_empty());
    assert_eq!(d.channel, ChannelChoice::Mixed);
}

#[test]
fn odd_path() {
    let root = tempdir().unwrap();
    let dir = root.path().join("dir with space");
    std::fs::create_dir(&dir).unwrap();
    let path = make_media(
        &dir,
        "sp ace's ünï.mp4",
        MediaSpec {
            seconds: 1.0,
            audio: AudioKind::Noise,
        },
    );
    assert!(probe(&tools(), &path).unwrap().has_audio);
    assert!(!decode_mono(&tools(), &path).unwrap().samples.is_empty());
}

/// A bare file name containing a colon must not be read as a protocol.
/// This is the only test that depends on the current directory.
#[cfg(unix)]
#[test]
fn relative_name_with_colon() {
    let (dir, path) = clip(AudioKind::Noise);
    std::fs::rename(path, dir.path().join("take:1.mp4")).unwrap();
    let tools = tools();
    std::env::set_current_dir(dir.path()).unwrap();
    let name = Path::new("take:1.mp4");
    assert!(probe(&tools, name).unwrap().has_audio);
    assert!(!decode_mono(&tools, name).unwrap().samples.is_empty());
}

#[test]
fn locate_missing_dir_falls_back_to_path() {
    let dir = tempdir().unwrap();
    let t = Tools::locate(Some(&dir.path().join("nope"))).unwrap();
    assert!(t.ffmpeg.is_file());
    assert!(t.ffprobe.is_file());
}

#[test]
fn locate_prefers_given_dir() {
    let dir = tempdir().unwrap();
    let ffmpeg = dir
        .path()
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&ffmpeg, b"").unwrap();
    let t = Tools::locate(Some(dir.path())).unwrap();
    assert_eq!(t.ffmpeg, ffmpeg);
    assert_ne!(t.ffprobe.parent(), Some(dir.path()));
}

#[test]
fn not_a_video_is_tool_failed() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("notes.mp4");
    std::fs::write(&path, "just some text\n").unwrap();
    let err = probe(&tools(), &path).unwrap_err();
    assert!(
        matches!(
            err,
            Error::ToolFailed {
                tool: "ffprobe",
                ..
            }
        ),
        "{err:?}"
    );
}
