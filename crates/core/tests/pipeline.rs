mod common;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use common::{make_media, noise, AudioKind, MediaSpec};
use plainview_core::case::Case;
use plainview_core::fingerprint::sha256_file;
use plainview_core::media::Tools;
use plainview_core::pipeline::{
    drop_playback_copy, forget_source, import_and_sync, import_and_sync_until, make_playback_copy,
    relocate_source, Progress, Stage,
};
use plainview_core::sync::{Placement, SyncQuality};
use plainview_core::{wav, Error, Result, SR};
use tempfile::{tempdir, TempDir};

const CLIP_S: f64 = 90.0;

/// One progress call: stage, source id, done, total.
type Step = (Stage, Option<String>, u64, u64);

/// Clips of one 120 s event, and the case made from them.
struct Setup {
    root: TempDir,
    event: PathBuf,
}

impl Setup {
    fn new() -> Self {
        let root = tempdir().unwrap();
        let event = root.path().join("event.wav");
        wav::write(&event, &noise(120)).unwrap();
        Self { root, event }
    }

    fn case_dir(&self) -> PathBuf {
        self.root.path().join("My case")
    }

    /// A clip of the event that starts `start_s` into it.
    fn clip(&self, name: &str, start_s: f64) -> PathBuf {
        self.clip_of(
            name,
            CLIP_S,
            AudioKind::FromWav(self.event.clone(), start_s),
        )
    }

    fn clip_of(&self, name: &str, seconds: f64, audio: AudioKind) -> PathBuf {
        let path = self.root.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        make_media(self.root.path(), name, MediaSpec { seconds, audio })
    }

    fn run(&self, add: &[PathBuf]) -> (Result<Case>, Vec<Step>) {
        let tools = Tools::locate(None).expect("ffmpeg and ffprobe on PATH");
        let mut steps = Vec::new();
        let result = import_and_sync(&self.case_dir(), add, &tools, &mut |p: Progress| {
            steps.push((p.stage, p.source_id.map(str::to_string), p.done, p.total));
        });
        (result, steps)
    }

    fn sync(&self, add: &[PathBuf]) -> Case {
        self.run(add).0.unwrap()
    }

    fn json(&self) -> PathBuf {
        self.case_dir().join("case.json")
    }

    fn audio(&self, id: &str) -> PathBuf {
        Case::audio_path(&self.case_dir(), id)
    }

    fn part(&self, id: &str) -> PathBuf {
        self.audio(id).with_extension("wav.part")
    }
}

fn placement<'a>(case: &'a Case, id: &str) -> &'a Placement {
    let sync = case.sync.as_ref().expect("a synced case");
    sync.placements.iter().find(|p| p.source_id == id).unwrap()
}

fn assert_offsets(case: &Case, expected: &[(&str, f64)]) {
    let sync = case.sync.as_ref().expect("a synced case");
    assert_eq!(sync.placements.len(), expected.len());
    for (p, &(id, offset_s)) in sync.placements.iter().zip(expected) {
        assert_eq!(p.source_id, id);
        assert!((p.offset_s - offset_s).abs() < 0.03, "{id}: {}", p.offset_s);
    }
}

fn stages(steps: &[Step], stage: Stage) -> Vec<&str> {
    let mut ids: Vec<&str> = steps
        .iter()
        .filter(|s| s.0 == stage)
        .map(|s| s.1.as_deref().unwrap_or(""))
        .collect();
    ids.dedup();
    ids
}

fn actions(case: &Case) -> Vec<&str> {
    case.log.iter().map(|e| e.action.as_str()).collect()
}

fn sha256(path: &Path) -> String {
    sha256_file(path, &mut |_, _| {}).unwrap()
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn syncs_three_clips() {
    let s = Setup::new();
    let clips = [
        s.clip("a.mp4", 0.0),
        s.clip("b.mp4", 0.5),
        s.clip("c.mp4", 20.0),
    ];
    let (result, steps) = s.run(&clips);
    let case = result.unwrap();

    assert_eq!(case.name, "My case");
    assert_offsets(&case, &[("a", 0.0), ("b", 0.5), ("c", 20.0)]);
    let sync = case.sync.as_ref().unwrap();
    assert_eq!(sync.reference_id, "a");
    assert!(sync
        .placements
        .iter()
        .all(|p| p.quality == SyncQuality::Good));
    for (source, clip) in case.sources.iter().zip(&clips) {
        assert_eq!(source.sha256.len(), 64);
        assert!(source.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(source.path, clip.canonicalize().unwrap());
        assert_eq!(
            source.file_name,
            clip.file_name().unwrap().to_str().unwrap()
        );
        assert_eq!(source.size_bytes, fs::metadata(clip).unwrap().len());
        assert_eq!((source.width, source.height), (160, 120));
        assert!((source.duration_s - CLIP_S).abs() < 0.2);
        assert!(source.has_audio);
    }
    assert_eq!(Case::open(&s.case_dir()).unwrap(), case);

    // c ends 20 s after a, so its audio is not all in a's.
    let tracks: Vec<_> = sync.tracks.iter().map(|t| &t.source_ids[..]).collect();
    assert_eq!(tracks, [&["a", "b"][..], &["c"]]);
    assert!(["a", "b", "c"].iter().all(|id| s.audio(id).is_file()));

    assert_eq!(actions(&case), ["fingerprint", "decode", "sync"]);
    for entry in &case.log {
        assert_eq!(entry.app_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(entry.at.len(), "1970-01-01T00:00:00Z".len());
    }

    assert_eq!(stages(&steps, Stage::Fingerprint), ["a", "b", "c"]);
    let size = case.sources[0].size_bytes;
    let last = steps
        .iter()
        .rfind(|p| p.0 == Stage::Fingerprint && p.1.as_deref() == Some("a"));
    assert_eq!(last.unwrap().2, size);
    assert_eq!(last.unwrap().3, size);
    let decode_and_sync: Vec<Step> = steps
        .iter()
        .filter(|p| p.0 != Stage::Fingerprint)
        .cloned()
        .collect();
    let mut expected = Vec::new();
    for id in ["a", "b", "c"] {
        expected.push((Stage::Decode, Some(id.to_string()), 0, 1));
        expected.push((Stage::Decode, Some(id.to_string()), 1, 1));
    }
    expected.push((Stage::Sync, None, 0, 1));
    expected.push((Stage::Sync, None, 1, 1));
    assert_eq!(decode_and_sync, expected);
}

#[test]
fn sources_are_untouched() {
    let s = Setup::new();
    let clips = [s.clip("a.mp4", 0.0), s.clip("b.mp4", 20.0)];
    let state = || {
        clips
            .iter()
            .map(|c| (fs::metadata(c).unwrap().len(), modified(c), sha256(c)))
            .collect::<Vec<_>>()
    };
    let before = state();
    s.sync(&clips);
    assert_eq!(state(), before);
}

#[test]
fn second_run_does_no_work() {
    let s = Setup::new();
    // The second clip repeats the first one's audio.
    let clips = [s.clip("a.mp4", 0.0), s.clip("b.mp4", 0.0)];
    let first = s.sync(&clips);
    let bytes = fs::read(s.json()).unwrap();
    let written = modified(&s.json());

    // Adding what is already there, under any spelling, changes nothing.
    let respelled = s.case_dir().join("../b.mp4");
    for add in [vec![], vec![clips[0].clone(), respelled]] {
        let (second, steps) = s.run(&add);
        assert_eq!(second.unwrap(), first);
        assert!(steps.is_empty(), "{steps:?}");
        assert_eq!(fs::read(s.json()).unwrap(), bytes);
        assert_eq!(modified(&s.json()), written);
    }
}

#[test]
fn adding_a_clip_later_resyncs() {
    let s = Setup::new();
    let two = s.sync(&[s.clip("a.mp4", 5.0), s.clip("b.mp4", 5.5)]);
    assert_offsets(&two, &[("a", 0.0), ("b", 0.5)]);

    // The new clip starts first, which moves the others.
    let (three, steps) = s.run(&[s.clip("c.mp4", 0.0)]);
    let three = three.unwrap();
    assert_offsets(&three, &[("a", 5.0), ("b", 5.5), ("c", 0.0)]);
    assert_eq!(three.sources[..2], two.sources);
    assert_eq!(stages(&steps, Stage::Fingerprint), ["c"]);
    assert_eq!(stages(&steps, Stage::Decode), ["c"]);
    let sync = three.sync.unwrap();
    assert_eq!(sync.tracks.len(), 2);
    assert_eq!(sync.tracks[0].source_ids, ["a", "b"]);
    assert_eq!(sync.tracks[0].offset_s, sync.placements[0].offset_s);
}

#[test]
fn partial_audio_is_redone() {
    let s = Setup::new();
    let clean = s.sync(&[s.clip("a.mp4", 0.0), s.clip("b.mp4", 20.0)]);
    let audio = fs::read(s.audio("a")).unwrap();

    fs::remove_file(s.audio("a")).unwrap();
    fs::write(s.part("a"), "half a wave").unwrap();
    let (redone, steps) = s.run(&[]);
    let redone = redone.unwrap();
    assert_eq!(stages(&steps, Stage::Decode), ["a"]);
    assert!(!s.part("a").exists());
    assert_eq!(fs::read(s.audio("a")).unwrap(), audio);
    assert_eq!(redone.sync, clean.sync);
    assert_eq!(redone.sources, clean.sources);
}

#[test]
fn silent_and_audioless_clips() {
    let s = Setup::new();
    let zeros = s.root.path().join("zeros.wav");
    wav::write(&zeros, &vec![0; 90 * SR as usize]).unwrap();
    let clips = [
        s.clip_of("mute.mp4", CLIP_S, AudioKind::None),
        s.clip_of("silent.mp4", CLIP_S, AudioKind::FromWav(zeros, 0.0)),
        s.clip("normal.mp4", 0.0),
    ];
    let case = s.sync(&clips);

    assert!(!case.sources[0].has_audio && case.sources[1].has_audio);
    for id in ["mute", "silent"] {
        assert_eq!(placement(&case, id).quality, SyncQuality::NoAudio);
        assert_eq!(placement(&case, id).offset_s, 0.0);
    }
    assert_eq!(placement(&case, "normal").quality, SyncQuality::Good);
    assert_eq!(case.sync.as_ref().unwrap().reference_id, "normal");
    assert!(s.run(&[]).1.is_empty());

    // The same holds when the audio comes from an earlier run.
    let mut unsynced = case.clone();
    unsynced.sync = None;
    unsynced.save(&s.case_dir()).unwrap();
    let (again, steps) = s.run(&[]);
    assert_eq!(again.unwrap().sync, case.sync);
    assert!(stages(&steps, Stage::Decode).is_empty());
}

#[test]
fn only_audioless_clips() {
    let s = Setup::new();
    let case = s.sync(&[
        s.clip_of("a.mp4", 2.0, AudioKind::None),
        s.clip_of("b.mp4", 2.0, AudioKind::None),
    ]);
    assert_offsets(&case, &[("a", 0.0), ("b", 0.0)]);
    assert_eq!(case.sync.as_ref().unwrap().reference_id, "a");
    assert_eq!(actions(&case), ["fingerprint", "sync"]);
}

#[test]
fn twins_share_a_track_and_both_keep_their_audio() {
    let s = Setup::new();
    let case = s.sync(&[s.clip("a.mp4", 3.0), s.clip("b.mp4", 3.0)]);
    let tracks = &case.sync.as_ref().unwrap().tracks;
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].id, "a");
    assert_eq!(tracks[0].source_ids, ["a", "b"]);
    assert_eq!(tracks[0].loudness.len(), 90);
    assert!(s.audio("a").is_file() && s.audio("b").is_file());

    // Nor is either decoded again.
    let (again, steps) = s.run(&[]);
    assert_eq!(again.unwrap().log, case.log);
    assert!(steps.is_empty(), "{steps:?}");
    assert!(s.audio("a").is_file() && s.audio("b").is_file());
}

#[test]
fn a_track_members_missing_audio_is_decoded_again() {
    let s = Setup::new();
    let before = s.sync(&[s.clip("a.mp4", 3.0), s.clip("b.mp4", 3.0)]);
    let audio = fs::read(s.audio("b")).unwrap();
    fs::remove_file(s.audio("b")).unwrap();

    let (after, steps) = s.run(&[]);
    assert_eq!(after.unwrap().sync, before.sync);
    assert_eq!(stages(&steps, Stage::Decode), ["b"]);
    assert_eq!(fs::read(s.audio("b")).unwrap(), audio);
}

#[test]
fn full_recording_replaces_an_excerpt_added_before_it() {
    let s = Setup::new();
    let excerpt = AudioKind::FromWav(s.event.clone(), 40.0);
    s.sync(&[s.clip_of("excerpt.mp4", 30.0, excerpt)]);
    assert!(s.audio("excerpt").is_file());

    let mut case = s.sync(&[s.clip("full.mp4", 0.0)]);
    assert_offsets(&case, &[("excerpt", 40.0), ("full", 0.0)]);
    let tracks = &case.sync.as_ref().unwrap().tracks;
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].id, "full");
    assert_eq!(tracks[0].source_ids, ["full", "excerpt"]);
    assert_eq!(tracks[0].offset_s, 0.0);
    assert_eq!(tracks[0].loudness.len(), 90);
    assert_eq!(placement(&case, "excerpt").track_id, "full");
    assert!(s.audio("full").is_file() && s.audio("excerpt").is_file());

    // The excerpt leads again once the full recording is gone.
    case.remove_source("full");
    case.save(&s.case_dir()).unwrap();
    let (case, steps) = s.run(&[]);
    assert_eq!(case.unwrap().sync.unwrap().tracks[0].id, "excerpt");
    assert!(stages(&steps, Stage::Decode).is_empty());
    assert!(s.audio("excerpt").is_file());
}

#[test]
fn audio_that_ends_before_its_picture_does_not_lead() {
    let s = Setup::new();
    let start = s.root.path().join("start.wav");
    let event = wav::read(&s.event).unwrap();
    wav::write(&start, &event[..40 * SR as usize]).unwrap();
    let short = s.clip_of("short.mp4", CLIP_S, AudioKind::FromWav(start, 0.0));

    let case = s.sync(&[short, s.clip("whole.mp4", 0.0)]);
    // Only the audio tells them apart.
    assert!((case.sources[0].duration_s - case.sources[1].duration_s).abs() < 0.2);
    assert_offsets(&case, &[("short", 0.0), ("whole", 0.0)]);
    let tracks = &case.sync.as_ref().unwrap().tracks;
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].source_ids, ["whole", "short"]);
    assert_eq!(tracks[0].loudness.len(), 90);
    assert!(s.audio("whole").is_file() && s.audio("short").is_file());
}

#[test]
fn a_recording_muted_halfway_keeps_its_own_track() {
    let s = Setup::new();
    let half = s.root.path().join("half.wav");
    let mut event = wav::read(&s.event).unwrap();
    event[45 * SR as usize..].fill(0);
    wav::write(&half, &event).unwrap();
    let muted = s.clip_of("muted.mp4", CLIP_S, AudioKind::FromWav(half, 0.0));

    let case = s.sync(&[muted, s.clip("whole.mp4", 0.0)]);
    assert_offsets(&case, &[("muted", 0.0), ("whole", 0.0)]);
    let tracks = &case.sync.as_ref().unwrap().tracks;
    assert_eq!(tracks.len(), 2, "{tracks:?}");
    assert!(s.audio("muted").is_file() && s.audio("whole").is_file());
}

#[test]
fn audio_shorter_than_its_file_is_logged() {
    let s = Setup::new();
    let start = s.root.path().join("start.wav");
    wav::write(&start, &noise(4)).unwrap();
    let short = s.clip_of("short.mp4", 10.0, AudioKind::FromWav(start, 0.0));
    let whole = s.clip_of("whole.mp4", 10.0, AudioKind::Noise);

    let case = s.sync(&[short, whole]);
    assert_eq!(
        actions(&case),
        ["fingerprint", "audio_short", "decode", "sync"]
    );
    let detail = &case.log[1].detail;
    assert!(detail.starts_with("short: 4.0"), "{detail}");
    assert!(detail.contains("10.0"), "{detail}");
    assert_eq!(Case::open(&s.case_dir()).unwrap().log, case.log);
}

#[test]
fn manual_offset_survives_resync() {
    let s = Setup::new();
    let mut case = s.sync(&[s.clip("a.mp4", 0.0), s.clip("b.mp4", 0.5)]);
    case.set_manual_offset("b", 12.5).unwrap();
    case.save(&s.case_dir()).unwrap();

    let case = s.sync(&[]);
    let b = placement(&case, "b");
    assert_eq!(b.offset_s, 12.5);
    assert_eq!(b.quality, SyncQuality::Manual);
    assert_eq!(b.rate, 1.0);
    assert_eq!((&b.synced_via, b.confidence_z), (&None, None));
    // Its place is no longer that of the audio it repeats.
    assert_eq!(b.track_id, "b");
    assert_eq!(placement(&case, "a").offset_s, 0.0);

    let case = s.sync(&[s.clip("c.mp4", 10.0)]);
    assert_eq!(placement(&case, "b").offset_s, 12.5);
    assert_eq!(placement(&case, "b").quality, SyncQuality::Manual);
    assert!((placement(&case, "c").offset_s - 10.0).abs() < 0.03);
}

#[test]
fn a_hand_placed_twin_keeps_its_own_track() {
    for moved in ["a", "b"] {
        let s = Setup::new();
        let mut case = s.sync(&[s.clip("a.mp4", 3.0), s.clip("b.mp4", 3.0)]);
        assert_eq!(case.sync.as_ref().unwrap().tracks.len(), 1);

        // Even where it was: placed by hand is placed by hand.
        case.set_manual_offset(moved, 0.0).unwrap();
        case.save(&s.case_dir()).unwrap();
        let case = s.sync(&[]);
        let tracks = &case.sync.as_ref().unwrap().tracks;
        let members: Vec<_> = tracks.iter().map(|t| &t.source_ids[..]).collect();
        assert_eq!(members, [["a"], ["b"]], "{moved} moved");
        assert!(tracks.iter().all(|t| t.loudness.len() == 90));
        assert!(s.audio("a").is_file() && s.audio("b").is_file());
        assert!(s.run(&[]).1.is_empty());
    }
}

#[test]
fn manual_offset_moves_the_timeline_start() {
    let s = Setup::new();
    // Solved, a starts 10 s after b.
    let mut case = s.sync(&[s.clip("a.mp4", 10.0), s.clip("b.mp4", 0.0)]);
    assert_offsets(&case, &[("a", 10.0), ("b", 0.0)]);

    // b is moved after a, which leaves a as the earliest.
    case.set_manual_offset("b", 4.0).unwrap();
    case.save(&s.case_dir()).unwrap();
    let mut case = s.sync(&[]);
    assert_offsets(&case, &[("a", 0.0), ("b", 4.0)]);
    assert_eq!(case.sync.as_ref().unwrap().tracks[0].offset_s, 0.0);

    // And well before it.
    case.set_manual_offset("b", -7.0).unwrap();
    case.save(&s.case_dir()).unwrap();
    let case = s.sync(&[]);
    assert_offsets(&case, &[("a", 7.0), ("b", 0.0)]);
    assert_eq!(
        case.sync.as_ref().unwrap().tracks[0].offset_s,
        placement(&case, "a").offset_s
    );

    // Moving the first source itself takes along what is placed after it.
    let mut case = case;
    case.set_manual_offset("a", 3.0).unwrap();
    case.save(&s.case_dir()).unwrap();
    let case = s.sync(&[]);
    assert_offsets(&case, &[("a", 7.0), ("b", 0.0)]);
    assert_eq!(placement(&case, "a").quality, SyncQuality::Manual);
}

#[test]
fn clips_without_audio_do_not_hold_the_timeline_start() {
    let s = Setup::new();
    let mute = s.clip_of("mute.mp4", 2.0, AudioKind::None);
    let mut case = s.sync(&[s.clip("a.mp4", 10.0), s.clip("b.mp4", 0.0), mute]);
    assert_offsets(&case, &[("a", 10.0), ("b", 0.0), ("mute", 0.0)]);

    for (b_after_a, a_start) in [(-7.0, 7.0), (-15.0, 15.0)] {
        case.set_manual_offset("b", b_after_a).unwrap();
        case.save(&s.case_dir()).unwrap();
        case = s.sync(&[]);
        assert_offsets(&case, &[("a", a_start), ("b", 0.0), ("mute", 0.0)]);
        assert_eq!(placement(&case, "mute").offset_s, 0.0);
    }

    // Once placed by hand, it counts like any other.
    case.set_manual_offset("mute", -20.0).unwrap();
    case.save(&s.case_dir()).unwrap();
    let case = s.sync(&[]);
    assert_offsets(&case, &[("a", 20.0), ("b", 5.0), ("mute", 0.0)]);
}

#[test]
fn manual_offsets_count_from_a_silent_first_source() {
    let s = Setup::new();
    let mute = s.clip_of("mute.mp4", 2.0, AudioKind::None);
    let mut case = s.sync(&[mute, s.clip("a.mp4", 0.0)]);

    for (offset_s, mute_start, a_start) in [(12.5, 0.0, 12.5), (-4.0, 4.0, 0.0)] {
        case.set_manual_offset("a", offset_s).unwrap();
        case.save(&s.case_dir()).unwrap();
        case = s.sync(&[]);
        assert_eq!(placement(&case, "mute").offset_s, mute_start);
        assert_eq!(placement(&case, "a").offset_s, a_start);
        assert_eq!(placement(&case, "mute").quality, SyncQuality::NoAudio);
        let tracks = &case.sync.as_ref().unwrap().tracks;
        assert_eq!(
            (tracks[0].offset_s, tracks[1].offset_s),
            (mute_start, a_start)
        );
    }
}

#[test]
fn no_sources_is_error() {
    let s = Setup::new();
    assert!(matches!(s.run(&[]).0, Err(Error::NoSources)));
}

#[test]
fn unusable_paths_are_not_added() {
    let s = Setup::new();
    let good = s.clip_of("good.mp4", 2.0, AudioKind::None);
    let missing = s.root.path().join("missing.mp4");
    let (result, steps) = s.run(&[good.clone(), missing.clone()]);
    assert!(matches!(result, Err(Error::Io { path, .. }) if path == missing));
    assert!(steps.is_empty());

    let text = s.root.path().join("notes.mp4");
    fs::write(&text, "just some text\n").unwrap();
    let (result, _) = s.run(&[good, text]);
    assert!(matches!(result, Err(Error::ToolFailed { .. })));

    assert!(Case::open(&s.case_dir()).unwrap().sources.is_empty());
}

#[test]
fn a_source_inside_the_case_folder_is_refused() {
    let s = Setup::new();
    let before = s.sync(&[s.clip_of("a.mp4", 2.0, AudioKind::Noise)]);
    let outside = s.clip_of("b.mp4", 2.0, AudioKind::Noise);
    let direct = s.clip_of("My case/direct.mp4", 2.0, AudioKind::Noise);
    let derived = s.audio("foo");
    fs::copy(&s.event, &derived).unwrap();

    let mut inside = vec![derived, direct];
    if cfg!(any(windows, target_os = "macos")) {
        // The same files under another spelling.
        inside.push(s.root.path().join("MY CASE/derived/AUDIO/foo.wav"));
        inside.push(s.root.path().join("my case/direct.mp4"));
    }
    for path in inside {
        let bytes = fs::read(&path).unwrap();
        // Nor is anything added along with it.
        let (result, steps) = s.run(&[outside.clone(), path.clone()]);
        assert!(path.is_file(), "{path:?} was deleted");
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(
            matches!(&result, Err(Error::BadCase(m)) if m.contains("inside the case folder")),
            "{path:?}: {result:?}"
        );
        assert!(steps.is_empty());
        assert_eq!(Case::open(&s.case_dir()).unwrap(), before);
    }
}

#[test]
fn missing_source_is_reported_and_nothing_deleted() {
    let s = Setup::new();
    let clip = s.clip("a.mp4", 0.0);
    let case = s.sync(std::slice::from_ref(&clip));
    let before = fs::read(s.json()).unwrap();

    fs::rename(&clip, s.root.path().join("moved.mp4")).unwrap();
    let (result, _) = s.run(&[]);
    assert!(matches!(result, Err(Error::Io { path, .. }) if path == case.sources[0].path));
    assert_eq!(fs::read(s.json()).unwrap(), before);
    assert!(s.audio("a").is_file());
}

#[test]
fn changed_source_is_refingerprinted() {
    let s = Setup::new();
    let before = s.sync(&[s.clip("a.mp4", 0.0), s.clip("b.mp4", 20.0)]);

    // a now starts 5 s into the event and is shorter.
    let audio = AudioKind::FromWav(s.event.clone(), 5.0);
    s.clip_of("a.mp4", 70.0, audio);
    let (after, steps) = s.run(&[]);
    let after = after.unwrap();

    assert_ne!(after.sources[0].sha256, before.sources[0].sha256);
    assert!((after.sources[0].duration_s - 70.0).abs() < 0.2);
    assert_eq!(after.sources[1], before.sources[1]);
    assert_eq!(stages(&steps, Stage::Fingerprint), ["a"]);
    assert_offsets(&after, &[("a", 0.0), ("b", 15.0)]);
    let changed: Vec<_> = after
        .log
        .iter()
        .filter(|e| e.action == "source_changed")
        .collect();
    assert_eq!(changed.len(), 1);
    assert!(changed[0].detail.contains(&before.sources[0].sha256));
    assert!(changed[0].detail.contains(&after.sources[0].sha256));
}

#[test]
fn touched_source_keeps_its_sync() {
    let s = Setup::new();
    let clip = s.clip("a.mp4", 0.0);
    let before = s.sync(std::slice::from_ref(&clip));
    let later = modified(&clip) + Duration::from_secs(100);
    File::options()
        .append(true)
        .open(&clip)
        .unwrap()
        .set_modified(later)
        .unwrap();

    let (after, steps) = s.run(&[]);
    let after = after.unwrap();
    assert_eq!(
        after.sources[0].modified_unix,
        before.sources[0].modified_unix + 100
    );
    assert_eq!(after.sync, before.sync);
    assert!(steps.iter().all(|p| p.0 == Stage::Fingerprint));
    assert!(!actions(&after).contains(&"source_changed"));
    assert!(s.run(&[]).1.is_empty());
}

#[test]
fn reused_id_never_gets_the_old_audio() {
    let s = Setup::new();
    let old = s.clip("one/cam.mp4", 20.0);
    let other = s.clip("other.mp4", 0.0);
    let mut case = s.sync(&[old, other]);
    assert_offsets(&case, &[("cam", 20.0), ("other", 0.0)]);
    assert!(case.remove_source("cam"));
    case.save(&s.case_dir()).unwrap();
    assert!(s.audio("cam").is_file());
    fs::write(s.part("cam"), "half a wave").unwrap();

    let (case, steps) = s.run(&[s.clip("two/cam.mp4", 5.0)]);
    let case = case.unwrap();
    assert_offsets(&case, &[("other", 0.0), ("cam", 5.0)]);
    assert!(stages(&steps, Stage::Decode).contains(&"cam"));
    assert!(!s.part("cam").exists());
}

#[test]
fn cancelled_run_keeps_its_work_and_resumes() {
    let s = Setup::new();
    let clips = [s.clip("a.mp4", 0.0), s.clip("b.mp4", 0.5)];
    let tools = Tools::locate(None).expect("ffmpeg and ffprobe on PATH");

    // Stopped as the first decode ends: the second is never started.
    let cancel = AtomicBool::new(false);
    let mut stages = Vec::new();
    let result = import_and_sync_until(
        &s.case_dir(),
        &clips,
        &tools,
        &mut |p: Progress| {
            stages.push(p.stage);
            if p.stage == Stage::Decode && p.done == 1 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
        &cancel,
    );
    assert!(matches!(result, Err(Error::Cancelled)));
    assert!(!stages.contains(&Stage::Sync));
    assert!(s.audio("a").exists() && !s.audio("b").exists());
    let saved = Case::open(&s.case_dir()).unwrap();
    assert_eq!(saved.sources.len(), 2);
    assert!(saved.sync.is_none());

    let (result, steps) = s.run(&[]);
    assert_eq!(result.unwrap().sync.unwrap().placements.len(), 2);
    assert!(steps.iter().all(|(stage, ..)| *stage != Stage::Fingerprint));
    let decoded: Vec<_> = steps
        .iter()
        .filter(|(stage, ..)| *stage == Stage::Decode)
        .map(|(_, id, ..)| id.clone().unwrap())
        .collect();
    assert_eq!(decoded, ["b", "b"]);
}

#[test]
fn cancelled_before_it_starts_fingerprints_nothing() {
    let s = Setup::new();
    let clips = [s.clip("a.mp4", 0.0)];
    let tools = Tools::locate(None).expect("ffmpeg and ffprobe on PATH");
    let mut calls = 0;
    let result = import_and_sync_until(
        &s.case_dir(),
        &clips,
        &tools,
        &mut |_| calls += 1,
        &AtomicBool::new(true),
    );
    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(calls, 0);
    assert_eq!(Case::open(&s.case_dir()).unwrap().sources[0].sha256, "");
}

#[test]
fn changed_source_loses_its_playback_copy() {
    let s = Setup::new();
    let a = s.clip("a.mp4", 0.0);
    let mut case = s.sync(std::slice::from_ref(&a));
    let copy = Case::playback_path(&s.case_dir(), "a.mp4");
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    fs::write(&copy, b"x").unwrap();
    case.set_playback_copy(
        "a",
        plainview_core::case::PlaybackCopy {
            file_name: "a.mp4".into(),
            width: 1,
            height: 1,
            encoder: "test".into(),
            made: "2026-01-01T00:00:00Z".into(),
        },
    )
    .unwrap();
    case.save(&s.case_dir()).unwrap();

    let other = s.clip("other.mp4", 3.0);
    fs::copy(&other, &a).unwrap();
    let case = s.sync(&[]);
    assert!(case.playback_copies.is_empty());
    assert!(!copy.exists());
}

#[test]
fn forgetting_a_source_deletes_what_was_derived_and_not_the_video() {
    let s = Setup::new();
    let clips = [s.clip("a.mp4", 0.0), s.clip("b.mp4", 0.5)];
    s.sync(&clips);
    let copy = Case::playback_path(&s.case_dir(), "a.mp4");
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    fs::write(&copy, b"x").unwrap();

    let case = forget_source(&s.case_dir(), "a").unwrap();
    assert_eq!(case.sources.len(), 1);
    assert!(case.sync.is_none());
    assert_eq!(case.log.last().unwrap().action, "source_removed");
    assert_eq!(Case::open(&s.case_dir()).unwrap(), case);
    assert!(!s.audio("a").exists() && !copy.exists());
    assert!(s.audio("b").exists() && clips[0].exists());

    assert!(matches!(
        forget_source(&s.case_dir(), "a"),
        Err(Error::BadCase(_))
    ));
    assert_eq!(placement(&s.sync(&[]), "b").offset_s, 0.0);
}

#[test]
fn a_moved_source_is_accepted_only_with_the_same_fingerprint() {
    let s = Setup::new();
    let a = s.clip("a.mp4", 0.0);
    let b = s.clip("b.mp4", 0.5);
    let before = s.sync(&[a.clone(), b.clone()]);

    let moved = s.root.path().join("elsewhere").join("renamed.mp4");
    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::rename(&a, &moved).unwrap();

    let refuse = |path: &Path| relocate_source(&s.case_dir(), "a", path, &mut |_, _| {});
    assert!(matches!(refuse(&b), Err(Error::BadCase(_))));
    let other = s.clip("other.mp4", 3.0);
    assert!(matches!(refuse(&other), Err(Error::BadCase(_))));
    assert!(matches!(refuse(&a), Err(Error::Io { .. })));
    let inside = s.case_dir().join("inside.mp4");
    fs::copy(&moved, &inside).unwrap();
    assert!(matches!(refuse(&inside), Err(Error::BadCase(_))));
    assert!(matches!(
        relocate_source(&s.case_dir(), "nope", &moved, &mut |_, _| {}),
        Err(Error::BadCase(_))
    ));
    assert_eq!(Case::open(&s.case_dir()).unwrap(), before);

    let case = refuse(&moved).unwrap();
    assert_eq!(case.sources[0].path, moved.canonicalize().unwrap());
    assert_eq!(case.sources[0].file_name, "renamed.mp4");
    assert_eq!(case.sources[0].sha256, before.sources[0].sha256);
    assert_eq!(case.log.last().unwrap().action, "source_relocated");
    // Its place is kept, and nothing is worked out again.
    assert_eq!(case.sync, before.sync);
    let (result, steps) = s.run(&[]);
    assert_eq!(result.unwrap().sync, before.sync);
    assert!(steps.is_empty());
}

#[test]
fn clearing_a_manual_offset_brings_the_measured_place_back() {
    let s = Setup::new();
    let mut case = s.sync(&[s.clip("a.mp4", 0.0), s.clip("b.mp4", 0.5)]);
    assert!(!case.clear_manual_offset("b"));
    assert!(case.sync.is_some());
    case.set_manual_offset("b", 12.5).unwrap();
    assert!(case.clear_manual_offset("b"));
    assert!(case.sync.is_none());
    case.save(&s.case_dir()).unwrap();
    assert!((placement(&s.sync(&[]), "b").offset_s - 0.5).abs() < 0.03);
}

#[test]
fn playback_copy_is_made_recorded_and_dropped() {
    let s = Setup::new();
    let a = s.clip_of("a.mp4", 5.0, AudioKind::Noise);
    let synced = s.sync(std::slice::from_ref(&a));
    let before = sha256_file(&a, &mut |_, _| {}).unwrap();
    let tools = Tools::locate(None).expect("ffmpeg and ffprobe on PATH");
    let never = AtomicBool::new(false);

    let mut seen = Vec::new();
    let case = make_playback_copy(
        &s.case_dir(),
        "a",
        &tools,
        Some(90),
        &mut |p| seen.push(p),
        &never,
    )
    .unwrap();
    let copy = &case.playback_copies["a"];
    assert_eq!((copy.width, copy.height), (120, 90));
    assert!(Case::playback_path(&s.case_dir(), &copy.file_name).is_file());
    assert!(seen.iter().all(|p| (0.0..=1.0).contains(p)));
    assert_eq!(case.log.last().unwrap().action, "playback_copy");
    // The copy changes nothing about the source or its place.
    assert_eq!(case.sources, synced.sources);
    assert_eq!(case.sync, synced.sync);
    assert_eq!(sha256_file(&a, &mut |_, _| {}).unwrap(), before);
    assert_eq!(Case::open(&s.case_dir()).unwrap(), case);

    // A second copy replaces the first.
    let case = make_playback_copy(&s.case_dir(), "a", &tools, None, &mut |_| {}, &never).unwrap();
    assert_eq!(case.playback_copies["a"].height, 120);
    let folder = s.case_dir().join("derived").join("playback");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

    // A stopped one leaves the source with none.
    let stopped = make_playback_copy(
        &s.case_dir(),
        "a",
        &tools,
        None,
        &mut |_| {},
        &AtomicBool::new(true),
    );
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert!(Case::open(&s.case_dir())
        .unwrap()
        .playback_copies
        .is_empty());
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);

    make_playback_copy(&s.case_dir(), "a", &tools, None, &mut |_| {}, &never).unwrap();
    let case = drop_playback_copy(&s.case_dir(), "a").unwrap();
    assert!(case.playback_copies.is_empty());
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    assert!(matches!(
        make_playback_copy(&s.case_dir(), "nope", &tools, None, &mut |_| {}, &never),
        Err(Error::BadCase(_))
    ));
}
