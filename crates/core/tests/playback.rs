mod common;

use std::fs;
use std::sync::atomic::AtomicBool;

use common::{make_media, AudioKind, MediaSpec};
use plainview_core::fingerprint::sha256_file;
use plainview_core::media::{probe, Tools};
use plainview_core::playback::{make_copy, make_test_clip, pick_encoder, TestClip};
use plainview_core::Error;

fn tools() -> Tools {
    Tools::locate(None).expect("ffmpeg and ffprobe on PATH")
}

fn sha(path: &std::path::Path) -> String {
    sha256_file(path, &mut |_, _| {}).unwrap()
}

#[test]
fn copy_keeps_length_and_sound_and_leaves_the_source_alone() {
    let dir = tempfile::tempdir().unwrap();
    let spec = MediaSpec {
        seconds: 4.0,
        audio: AudioKind::Noise,
    };
    let src = make_media(dir.path(), "sp ace's ünï.mp4", spec);
    let before = sha(&src);
    let tools = tools();
    let encoder = pick_encoder(&tools).unwrap();
    let dst = dir
        .path()
        .join("derived")
        .join("playback")
        .join(format!("a.{}", encoder.format));

    let mut seen = Vec::new();
    make_copy(
        &tools,
        encoder,
        &src,
        &dst,
        None,
        &mut |s| seen.push(s),
        &AtomicBool::new(false),
    )
    .unwrap();

    let copy = probe(&tools, &dst).unwrap();
    assert!((copy.duration_s - 4.0).abs() < 0.3, "{}", copy.duration_s);
    assert_eq!((copy.width, copy.height), (160, 120));
    assert!(copy.has_audio);
    assert!(seen.windows(2).all(|w| w[0] <= w[1]));
    assert!(seen.last().is_some_and(|s| *s > 3.0), "{seen:?}");
    assert_eq!(sha(&src), before);
    assert_eq!(fs::read_dir(dst.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn copy_can_be_made_smaller_and_of_a_silent_video() {
    let dir = tempfile::tempdir().unwrap();
    let spec = MediaSpec {
        seconds: 2.0,
        audio: AudioKind::None,
    };
    let src = make_media(dir.path(), "a.mp4", spec);
    let tools = tools();
    let encoder = pick_encoder(&tools).unwrap();
    let dst = dir.path().join(format!("small.{}", encoder.format));
    make_copy(
        &tools,
        encoder,
        &src,
        &dst,
        Some(90),
        &mut |_| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    let copy = probe(&tools, &dst).unwrap();
    assert_eq!((copy.width, copy.height), (120, 90));
    assert!(!copy.has_audio);

    // A limit above the picture's own height changes nothing.
    let dst = dir.path().join(format!("same.{}", encoder.format));
    make_copy(
        &tools,
        encoder,
        &src,
        &dst,
        Some(720),
        &mut |_| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(probe(&tools, &dst).unwrap().height, 120);
}

#[test]
fn a_stopped_or_failed_copy_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let spec = MediaSpec {
        seconds: 2.0,
        audio: AudioKind::Noise,
    };
    let src = make_media(dir.path(), "a.mp4", spec);
    let tools = tools();
    let encoder = pick_encoder(&tools).unwrap();
    let out = dir.path().join("out");
    let dst = out.join(format!("a.{}", encoder.format));

    let stopped = make_copy(
        &tools,
        encoder,
        &src,
        &dst,
        None,
        &mut |_| {},
        &AtomicBool::new(true),
    );
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);

    let text = dir.path().join("not a video.mp4");
    fs::write(&text, "hello").unwrap();
    let failed = make_copy(
        &tools,
        encoder,
        &text,
        &dst,
        None,
        &mut |_| {},
        &AtomicBool::new(false),
    );
    assert!(matches!(
        failed,
        Err(Error::ToolFailed { tool: "ffmpeg", .. })
    ));
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
}

#[test]
fn test_clip_has_the_asked_size_length_and_sound() {
    let dir = tempfile::tempdir().unwrap();
    let tools = tools();
    let encoder = pick_encoder(&tools).unwrap();
    let dst = dir.path().join(format!("clip.{}", encoder.format));
    let clip = TestClip {
        width: 320,
        height: 240,
        seconds: 3.0,
        start_s: 2.5,
    };
    make_test_clip(&tools, encoder, clip, &dst).unwrap();
    let made = probe(&tools, &dst).unwrap();
    assert_eq!((made.width, made.height), (320, 240));
    assert!((made.duration_s - 3.0).abs() < 0.3, "{}", made.duration_s);
    assert!(made.has_audio);
}
