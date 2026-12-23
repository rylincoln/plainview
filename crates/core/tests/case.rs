use std::fs;
use std::path::{Path, PathBuf};

use plainview_core::case::{Case, LogEntry, PlaybackCopy, Quote, SourceFile};
use plainview_core::correlate::DriftWindow;
use plainview_core::drift::DriftStatus;
use plainview_core::media::ChannelChoice;
use plainview_core::sync::{Placement, SyncQuality, SyncResult, Track};
use plainview_core::{wav, Error};
use tempfile::TempDir;

fn new_case() -> (TempDir, Case) {
    let dir = tempfile::tempdir().unwrap();
    let case = Case::create(dir.path(), "Test case").unwrap();
    (dir, case)
}

fn source(id: &str, path: &str) -> SourceFile {
    SourceFile {
        id: id.to_string(),
        path: PathBuf::from(path),
        file_name: Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        size_bytes: 1234,
        modified_unix: 1_700_000_000,
        sha256: "0".repeat(64),
        duration_s: 90.5,
        width: 1920,
        height: 1080,
        has_audio: true,
        channel: ChannelChoice::LeftOnly,
    }
}

/// A sync with numbers that have no short decimal form.
fn sync_of(id: &str) -> SyncResult {
    SyncResult {
        reference_id: id.to_string(),
        placements: vec![Placement {
            source_id: id.to_string(),
            offset_s: 0.1 + 0.2,
            rate: 1.0 / (1.0 + 1.0e-5 / 3.0),
            synced_via: None,
            confidence_z: Some(8_641.975 / 7.0),
            quality: SyncQuality::Good,
            drift: vec![DriftWindow {
                at_s: 600.0,
                lag_s: -0.07,
                z: 33.3,
            }],
            drift_status: DriftStatus::Steady,
            track_id: id.to_string(),
        }],
        tracks: vec![Track {
            id: id.to_string(),
            source_ids: vec![id.to_string()],
            offset_s: 0.1 + 0.2,
            rate: 1.0,
            loudness: "0123".to_string(),
        }],
    }
}

fn assert_bad_case<T: std::fmt::Debug>(result: plainview_core::Result<T>) -> String {
    match result {
        Err(Error::BadCase(message)) => message,
        other => panic!("expected BadCase, got {other:?}"),
    }
}

#[test]
fn create_save_open_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let case_dir = dir.path().join("not/yet/there");
    let mut case = Case::create(&case_dir, "Test case").unwrap();
    assert_eq!(case.schema_version, 1);
    assert_eq!(case.name, "Test case");
    assert_eq!(case.created.len(), "1970-01-01T00:00:00Z".len());
    assert!(case.created.ends_with('Z'));
    assert!(case.sources.is_empty() && case.sync.is_none());
    assert!(case.manual_offsets.is_empty() && case.log.is_empty());
    assert_eq!(Case::open(&case_dir).unwrap(), case);

    case.sources.push(source("cam", "/a/cam.mp4"));
    case.set_manual_offset("cam", -2.5).unwrap();
    case.sync = Some(sync_of("cam"));
    case.log.push(LogEntry {
        at: case.created.clone(),
        app_version: "0.1.0".to_string(),
        action: "sync".to_string(),
        detail: "one source".to_string(),
    });
    case.save(&case_dir).unwrap();

    assert_eq!(Case::open(&case_dir).unwrap(), case);
    assert!(case_dir.join("case.json").is_file());
    assert!(!case_dir.join("case.json.tmp").exists());

    let empty = tempfile::tempdir().unwrap();
    let message = assert_bad_case(Case::open(empty.path()));
    assert!(message.contains("no case"), "{message}");
}

#[test]
fn floats_survive_reopening_exactly() {
    let (dir, mut c) = new_case();
    for n in 0..200 {
        let id = format!("s{n}");
        c.sources.push(source(&id, "/a/clip.mp4"));
        c.set_manual_offset(&id, f64::from(n) * 1000.0 / 7.0 + 0.1)
            .unwrap();
    }
    c.save(dir.path()).unwrap();
    assert_eq!(Case::open(dir.path()).unwrap(), c);
}

#[test]
fn a_case_that_would_not_reopen_is_not_saved() {
    let (dir, mut c) = new_case();
    c.sources.push(source("cam", "/a/cam.mp4"));
    c.save(dir.path()).unwrap();
    let saved = fs::read(dir.path().join("case.json")).unwrap();

    for offset_s in [f64::NAN, f64::INFINITY] {
        // Past the check in `set_manual_offset`.
        c.manual_offsets.insert("cam".to_string(), offset_s);
        assert_bad_case(c.save(dir.path()));
        assert_eq!(fs::read(dir.path().join("case.json")).unwrap(), saved);
        assert!(!dir.path().join("case.json.tmp").exists());
    }
}

#[test]
fn create_twice_fails() {
    let (dir, case) = new_case();
    assert_bad_case(Case::create(dir.path(), "Other"));
    assert_eq!(Case::open(dir.path()).unwrap(), case);
}

#[test]
fn open_rejects_future_schema() {
    let (dir, _) = new_case();
    // A later schema may not have today's fields.
    fs::write(dir.path().join("case.json"), r#"{"schema_version": 2}"#).unwrap();
    let message = assert_bad_case(Case::open(dir.path()));
    assert!(message.contains("version 2"), "{message}");
}

#[test]
fn open_rejects_garbage() {
    let (dir, _) = new_case();
    fs::write(dir.path().join("case.json"), "not json").unwrap();
    assert_bad_case(Case::open(dir.path()));
}

#[test]
fn ids_are_slugs() {
    let (_dir, c) = new_case();
    assert_eq!(
        c.new_source_id(Path::new("/x/Front Cam (1).MP4")),
        "front-cam-1"
    );
}

#[test]
fn same_name_different_folder_gets_distinct_ids() {
    let (dir, mut c) = new_case();
    let d = dir.path();
    let id1 = c.new_source_id(Path::new("/a/video.mp4"));
    assert_eq!(id1, "video");
    c.sources.push(source(&id1, "/a/video.mp4"));

    let id2 = c.new_source_id(Path::new("/b/video.mp4"));
    assert_eq!(id2, "video-2");
    assert_ne!(Case::audio_path(d, "video"), Case::audio_path(d, "video-2"));
    assert_eq!(
        Case::audio_path(d, "video-2"),
        d.join("derived").join("audio").join("video-2.wav")
    );

    c.sources.push(source(&id2, "/b/video.mp4"));
    assert_eq!(c.new_source_id(Path::new("/c/Video.mov")), "video-3");
}

#[test]
fn ids_of_long_names_are_cut_short() {
    let (_dir, mut c) = new_case();
    let name = format!("/x/{}.mp4", "a".repeat(200));
    let id = c.new_source_id(Path::new(&name));
    assert_eq!(id, "a".repeat(64));
    c.sources.push(source(&id, &name));
    assert_eq!(c.new_source_id(Path::new(&name)), format!("{id}-2"));

    // Not cut to end in a dash.
    let name = format!("/x/{} {}.mp4", "b".repeat(63), "c".repeat(9));
    assert_eq!(c.new_source_id(Path::new(&name)), "b".repeat(63));
}

#[test]
fn unnameable_stem() {
    let (_dir, c) = new_case();
    assert_eq!(c.new_source_id(Path::new("/x/你好.mp4")), "source");
}

#[test]
fn remove_clears_sync_and_manual() {
    let (_dir, mut c) = new_case();
    c.sources.push(source("a", "/a/a.mp4"));
    c.sources.push(source("b", "/a/b.mp4"));
    c.set_manual_offset("a", 1.0).unwrap();
    c.set_manual_offset("b", 2.0).unwrap();
    c.sync = Some(sync_of("a"));

    let before = c.clone();
    assert!(!c.remove_source("nope"));
    assert_eq!(c, before);

    assert!(c.remove_source("a"));
    assert_eq!(c.sources, [source("b", "/a/b.mp4")]);
    assert!(c.sync.is_none());
    assert_eq!(c.manual_offsets.keys().collect::<Vec<_>>(), ["b"]);
}

#[test]
fn manual_offset_unknown_id() {
    let (_dir, mut c) = new_case();
    c.sources.push(source("a", "/a/a.mp4"));
    c.sync = Some(sync_of("a"));
    let before = c.clone();
    assert_bad_case(c.set_manual_offset("nope", 1.0));
    // JSON has no way to write these, so the case could not be reopened.
    assert_bad_case(c.set_manual_offset("a", f64::NAN));
    assert_bad_case(c.set_manual_offset("a", f64::INFINITY));
    assert_eq!(c, before);

    c.set_manual_offset("a", -3.25).unwrap();
    assert_eq!(c.manual_offsets["a"], -3.25);
    assert!(c.sync.is_none());
}

#[test]
fn wav_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("derived/audio/clip.wav");
    let samples = [0, 1, -1, i16::MAX, i16::MIN, 1234];

    wav::write(&path, &samples).unwrap();
    assert_eq!(wav::read(&path).unwrap(), samples);
    assert!(!dir.path().join("derived/audio/clip.wav.part").exists());

    wav::write(&path, &[]).unwrap();
    assert!(wav::read(&path).unwrap().is_empty());

    let missing = dir.path().join("missing.wav");
    assert!(matches!(wav::read(&missing), Err(Error::Io { path, .. }) if path == missing));
}

#[test]
fn wav_range_is_the_requested_slice() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clip.wav");
    let samples: Vec<i16> = (0..20_000).collect();
    wav::write(&path, &samples).unwrap();
    assert_eq!(wav::sample_count(&path).unwrap(), samples.len());

    let range = |start, len| wav::read_range(&path, start, len).unwrap();
    assert_eq!(range(0, 20_000), samples);
    assert_eq!(range(0, 3), samples[..3]);
    assert_eq!(range(12_345, 6_000), samples[12_345..18_345]);
    // Clamped at the end of the file.
    assert_eq!(range(19_990, 100), samples[19_990..]);
    assert_eq!(range(5, usize::MAX), samples[5..]);
    assert!(range(20_000, 1).is_empty());
    assert!(range(usize::MAX, 1).is_empty());
    assert!(range(7, 0).is_empty());

    let missing = dir.path().join("missing.wav");
    let result = wav::read_range(&missing, 0, 1);
    assert!(matches!(result, Err(Error::Io { path, .. }) if path == missing));
}

#[test]
fn wav_wrong_format_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stereo.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 44_100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    for sample in [1_i16, 2, 3, 4] {
        writer.write_sample(sample).unwrap();
    }
    writer.finalize().unwrap();

    let message = assert_bad_case(wav::read(&path));
    assert!(message.contains("stereo.wav"), "{message}");
    assert!(message.contains("44100 Hz, 2 channel"), "{message}");
    assert_bad_case(wav::read_range(&path, 0, 1));

    let garbage = dir.path().join("garbage.wav");
    fs::write(&garbage, "not a wave file at all").unwrap();
    assert_bad_case(wav::read(&garbage));
}

#[test]
fn case_json_is_pretty_and_stable() {
    let (dir, mut c) = new_case();
    let json = dir.path().join("case.json");
    for id in ["b", "c", "a"] {
        c.sources.push(source(id, "/a/clip.mp4"));
        c.set_manual_offset(id, 1.5).unwrap();
    }
    c.sync = Some(sync_of("a"));

    c.save(dir.path()).unwrap();
    let first = fs::read(&json).unwrap();
    Case::open(dir.path()).unwrap().save(dir.path()).unwrap();
    assert_eq!(fs::read(&json).unwrap(), first);

    let text = String::from_utf8(first).unwrap();
    assert!(text.starts_with("{\n  \"schema_version\": 1,\n"), "{text}");
    assert!(text.ends_with("}\n"));
    assert!(text.contains("\"manual_offsets\": {\n    \"a\": 1.5,\n    \"b\": 1.5,"));
}

#[test]
fn open_rejects_unsafe_ids() {
    let (dir, mut case) = new_case();
    case.sources.push(source("cam-1", "/a/cam.mp4"));
    case.set_manual_offset("cam-1", 1.5).unwrap();
    case.sync = Some(sync_of("cam-1"));
    case.save(dir.path()).unwrap();
    assert_eq!(Case::open(dir.path()).unwrap(), case);

    let json = dir.path().join("case.json");
    let good: serde_json::Value = serde_json::from_slice(&fs::read(&json).unwrap()).unwrap();
    for pointer in [
        "/sources/0/id",
        "/sync/reference_id",
        "/sync/placements/0/source_id",
        "/sync/placements/0/synced_via",
        "/sync/placements/0/track_id",
        "/sync/tracks/0/id",
        "/sync/tracks/0/source_ids/0",
    ] {
        for id in ["../../x", "", "Cam", "a.b", "a\\b", "é"] {
            let mut bad = good.clone();
            *bad.pointer_mut(pointer).unwrap() = id.into();
            fs::write(&json, bad.to_string()).unwrap();
            let message = assert_bad_case(Case::open(dir.path()));
            assert!(message.contains("source id"), "{pointer} {id}: {message}");
        }
    }

    let mut bad = good.clone();
    bad["manual_offsets"] = serde_json::json!({ "../../x": 1.0 });
    fs::write(&json, bad.to_string()).unwrap();
    assert_bad_case(Case::open(dir.path()));
}

#[cfg(unix)]
#[test]
fn temp_files_do_not_follow_symlinks() {
    use std::os::unix::fs::symlink;

    let (dir, case) = new_case();
    let victim = dir.path().join("victim");
    fs::write(&victim, "precious").unwrap();

    symlink(&victim, dir.path().join("case.json.tmp")).unwrap();
    case.save(dir.path()).unwrap();
    assert_eq!(fs::read(&victim).unwrap(), b"precious");
    assert_eq!(Case::open(dir.path()).unwrap(), case);

    let audio = dir.path().join("clip.wav");
    symlink(&victim, dir.path().join("clip.wav.part")).unwrap();
    wav::write(&audio, &[1, 2, 3]).unwrap();
    assert_eq!(fs::read(&victim).unwrap(), b"precious");
    assert_eq!(wav::read(&audio).unwrap(), [1, 2, 3]);
    assert!(!fs::symlink_metadata(&audio).unwrap().is_symlink());
}

#[test]
fn leftover_temp_files_are_replaced() {
    let (dir, case) = new_case();
    fs::write(dir.path().join("case.json.tmp"), "half a ca").unwrap();
    case.save(dir.path()).unwrap();
    assert_eq!(Case::open(dir.path()).unwrap(), case);

    let audio = dir.path().join("clip.wav");
    fs::write(dir.path().join("clip.wav.part"), "half a wave").unwrap();
    wav::write(&audio, &[1, 2, 3]).unwrap();
    assert_eq!(wav::read(&audio).unwrap(), [1, 2, 3]);
}

fn copy_of(file_name: &str) -> PlaybackCopy {
    PlaybackCopy {
        file_name: file_name.to_string(),
        width: 640,
        height: 360,
        encoder: "test".to_string(),
        made: "2026-01-01T00:00:00Z".to_string(),
    }
}

#[test]
fn a_case_without_the_newer_fields_still_opens() {
    let (dir, c) = new_case();
    let json = fs::read_to_string(dir.path().join("case.json")).unwrap();
    assert!(!json.contains("playback_copies") && !json.contains("wall_clock"));
    assert_eq!(Case::open(dir.path()).unwrap(), c);
}

#[test]
fn wall_clock_and_playback_copy_round_trip() {
    let (dir, mut c) = new_case();
    c.sources.push(source("a", "/a/a.mp4"));
    c.set_wall_clock("a", 12.5, "2024-02-29T23:59:59").unwrap();
    c.set_playback_copy("a", copy_of("a.mp4")).unwrap();
    c.save(dir.path()).unwrap();
    assert_eq!(Case::open(dir.path()).unwrap(), c);
}

#[test]
fn wall_clock_rejects_bad_input() {
    let (_dir, mut c) = new_case();
    c.sources.push(source("a", "/a/a.mp4"));
    for at in [
        "2023-02-29T00:00:00",
        "2024-13-01T00:00:00",
        "2024-01-01T24:00:00",
        "2024-01-01 00:00:00",
        "2024-01-01T00:00:00Z",
        "",
    ] {
        assert!(
            matches!(c.set_wall_clock("a", 0.0, at), Err(Error::BadCase(_))),
            "{at}"
        );
    }
    assert!(matches!(
        c.set_wall_clock("a", -1.0, "2024-01-01T00:00:00"),
        Err(Error::BadCase(_))
    ));
    assert!(matches!(
        c.set_wall_clock("a", f64::NAN, "2024-01-01T00:00:00"),
        Err(Error::BadCase(_))
    ));
    assert!(matches!(
        c.set_wall_clock("b", 0.0, "2024-01-01T00:00:00"),
        Err(Error::BadCase(_))
    ));
    assert!(c.wall_clock.is_none());
}

#[test]
fn playback_copy_name_must_be_the_id_and_an_extension() {
    let (dir, mut c) = new_case();
    c.sources.push(source("a", "/a/a.mp4"));
    for name in [
        "b.mp4", "a", "a.", "a.MP4", "../a.mp4", "a.mp4/x", "a.b.mp4",
    ] {
        assert!(
            matches!(
                c.set_playback_copy("a", copy_of(name)),
                Err(Error::BadCase(_))
            ),
            "{name}"
        );
    }
    assert!(matches!(
        c.set_playback_copy("b", copy_of("b.mp4")),
        Err(Error::BadCase(_))
    ));

    // One written into the file by hand is caught on open.
    c.set_playback_copy("a", copy_of("a.mp4")).unwrap();
    c.save(dir.path()).unwrap();
    let path = dir.path().join("case.json");
    let json = fs::read_to_string(&path)
        .unwrap()
        .replace("\"a.mp4\"", "\"../a.mp4\"");
    fs::write(&path, json).unwrap();
    assert!(matches!(Case::open(dir.path()), Err(Error::BadCase(_))));
}

#[test]
fn remove_clears_playback_copy_and_its_wall_clock() {
    let (_dir, mut c) = new_case();
    c.sources.push(source("a", "/a/a.mp4"));
    c.sources.push(source("b", "/a/b.mp4"));
    c.set_playback_copy("a", copy_of("a.mp4")).unwrap();
    c.set_wall_clock("b", 1.0, "2024-01-01T00:00:00").unwrap();

    assert!(c.remove_source("a"));
    assert!(c.playback_copies.is_empty());
    assert!(c.wall_clock.is_some());
    assert!(c.remove_source("b"));
    assert!(c.wall_clock.is_none());
}

#[test]
fn remove_playback_deletes_only_that_source_files() {
    let (dir, mut c) = new_case();
    c.sources.push(source("a", "/a/a.mp4"));
    c.sources.push(source("a-2", "/b/a.mp4"));
    c.set_playback_copy("a", copy_of("a.mp4")).unwrap();
    c.set_playback_copy("a-2", copy_of("a-2.mp4")).unwrap();
    let folder = dir.path().join("derived").join("playback");
    fs::create_dir_all(&folder).unwrap();
    for name in ["a.mp4", "a.webm.part", "a-2.mp4"] {
        fs::write(folder.join(name), b"x").unwrap();
    }

    c.remove_playback(dir.path(), "a").unwrap();
    assert_eq!(c.playback_copies.keys().collect::<Vec<_>>(), ["a-2"]);
    assert_eq!(
        Case::playback_path(dir.path(), "a-2.mp4"),
        folder.join("a-2.mp4")
    );
    let left: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, ["a-2.mp4"]);

    // With no folder there is nothing to delete.
    let (empty, mut c) = new_case();
    c.remove_playback(empty.path(), "a").unwrap();
}

#[test]
fn speakers_are_named_and_their_ids_never_given_out_twice() {
    let (dir, mut case) = new_case();
    assert_eq!(case.add_speaker("  Officer   One ").unwrap(), "s1");
    assert_eq!(case.add_speaker("Driver").unwrap(), "s2");
    assert_eq!(case.speakers[0].name, "Officer One");

    assert!(case.remove_speaker("s2"));
    assert!(!case.remove_speaker("s2"));
    assert_eq!(case.add_speaker("Passenger").unwrap(), "s3");

    case.rename_speaker("s1", "Officer A").unwrap();
    // Its own name in other capitals is no clash.
    case.rename_speaker("s1", "officer a").unwrap();
    assert!(matches!(
        case.rename_speaker("s9", "Nobody"),
        Err(Error::BadCase(_))
    ));

    case.save(dir.path()).unwrap();
    assert_eq!(Case::open(dir.path()).unwrap(), case);
}

#[test]
fn a_speaker_needs_a_name_of_their_own() {
    let (_dir, mut case) = new_case();
    case.add_speaker("Driver").unwrap();
    for name in ["", "   ", "driver", " DRIVER "] {
        assert!(matches!(case.add_speaker(name), Err(Error::BadCase(_))));
    }
    case.add_speaker("Passenger").unwrap();
    assert!(matches!(
        case.rename_speaker("s2", "Driver"),
        Err(Error::BadCase(_))
    ));
    assert_eq!(case.speakers.len(), 2);
}

#[test]
fn a_case_without_speakers_opens_and_one_with_bad_ids_does_not() {
    let (dir, case) = new_case();
    let path = dir.path().join("case.json");
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("speakers"));
    assert!(case.speakers.is_empty());

    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    for speakers in [
        // An id that was never given out.
        serde_json::json!([{"id": "s2", "name": "A"}]),
        serde_json::json!([{"id": "../x", "name": "A"}]),
        serde_json::json!([{"id": "s1", "name": "A"}, {"id": "s1", "name": "B"}]),
    ] {
        json["speakers"] = speakers;
        json["speakers_made"] = serde_json::json!(1);
        fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(matches!(Case::open(dir.path()), Err(Error::BadCase(_))));
    }
}

#[test]
fn flags_mark_moments_in_a_source_and_outlive_it() {
    let (dir, mut case) = new_case();
    case.sources.push(source("cam", "/videos/cam.mp4"));
    let quote = Quote {
        source_id: "cam".to_string(),
        first: 3,
        end: 5,
        heard: "what for?".to_string(),
        text: "What for?".to_string(),
    };
    assert_eq!(
        case.add_flag("cam", 12.5, "  First.  ", None).unwrap(),
        "f1"
    );
    assert_eq!(case.add_flag("cam", 90.5, "", Some(quote)).unwrap(), "f2");
    assert_eq!(case.flags[0].note, "First.");
    assert!(case.flags[0].created.ends_with('Z'));

    for moment in [-0.1, 90.6, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            case.add_flag("cam", moment, "", None),
            Err(Error::BadCase(_))
        ));
    }
    assert!(matches!(
        case.add_flag("other", 1.0, "", None),
        Err(Error::BadCase(_))
    ));

    case.set_flag_note("f2", "Second.").unwrap();
    assert!(case.set_flag_note("f9", "x").is_err());
    assert!(case.remove_flag("f1"));
    assert!(!case.remove_flag("f1"));
    // Its number is not given to another.
    assert_eq!(case.add_flag("cam", 1.0, "", None).unwrap(), "f3");

    case.save(dir.path()).unwrap();
    assert_eq!(Case::open(dir.path()).unwrap(), case);

    // The reviewer's note is not lost with the video.
    assert!(case.remove_source("cam"));
    assert_eq!(case.flags.len(), 2);
    case.save(dir.path()).unwrap();
    assert_eq!(Case::open(dir.path()).unwrap().flags.len(), 2);
}

#[test]
fn a_case_with_flags_that_point_nowhere_is_refused() {
    let (dir, mut case) = new_case();
    case.sources.push(source("cam", "/videos/cam.mp4"));
    case.add_flag("cam", 1.0, "", None).unwrap();
    case.save(dir.path()).unwrap();
    let path = dir.path().join("case.json");
    let good: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();

    let changes: [(&str, serde_json::Value); 5] = [
        ("id", serde_json::json!("f2")),
        ("id", serde_json::json!("f01")),
        ("source_id", serde_json::json!("../x")),
        ("local_s", serde_json::json!(-1.0)),
        (
            "quote",
            serde_json::json!({"source_id": "cam", "first": 2, "end": 2, "heard": "", "text": ""}),
        ),
    ];
    for (key, value) in changes {
        let mut json = good.clone();
        json["flags"][0][key] = value;
        fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(
            matches!(Case::open(dir.path()), Err(Error::BadCase(_))),
            "{key}"
        );
    }
}
