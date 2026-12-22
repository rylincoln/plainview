#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use common::{make_media, noise, AudioKind, MediaSpec};
use plainview_app::session::{CaseView, ClockReading, ImportEvent, Session};
use plainview_app::store::Store;
use plainview_core::wav;
use tempfile::{tempdir, TempDir};

struct Setup {
    root: TempDir,
    session: Session,
}

impl Setup {
    fn new() -> Self {
        let root = tempdir().unwrap();
        let session = Session::new(Store::new(root.path().join("app data")));
        Self { root, session }
    }

    fn case_dir(&self) -> PathBuf {
        self.root.path().join("case")
    }

    /// Two clips of one event, the second starting half a second later.
    fn clips(&self) -> Vec<PathBuf> {
        let event = self.root.path().join("event.wav");
        wav::write(&event, &noise(60)).unwrap();
        ["a.mp4", "b.mp4"]
            .iter()
            .zip([0.0, 0.5])
            .map(|(name, start_s)| {
                let audio = AudioKind::FromWav(event.clone(), start_s);
                let spec = MediaSpec {
                    seconds: 40.0,
                    audio,
                };
                make_media(self.root.path(), name, spec)
            })
            .collect()
    }

    fn import(&self, add: Vec<PathBuf>) -> Receiver<ImportEvent> {
        let (tx, rx) = channel();
        self.session
            .start_import(add, move |event| tx.send(event).unwrap())
            .unwrap();
        rx
    }

    /// Imports and waits for the end: every event, the last being how it ended.
    fn import_all(&self, add: Vec<PathBuf>) -> Vec<ImportEvent> {
        let rx = self.import(add);
        let mut events = Vec::new();
        loop {
            let event = rx.recv_timeout(Duration::from_secs(120)).unwrap();
            let ended = !matches!(event, ImportEvent::Progress { .. });
            events.push(event);
            if ended {
                return events;
            }
        }
    }

    fn imported(&self) -> CaseView {
        self.session.create(&self.case_dir(), "Test").unwrap();
        match self.import_all(self.clips()).pop() {
            Some(ImportEvent::Finished { view }) => view,
            other => panic!("import ended with {other:?}"),
        }
    }
}

fn offset(view: &CaseView, id: &str) -> f64 {
    let sync = view.case.sync.as_ref().unwrap();
    let placement = sync.placements.iter().find(|p| p.source_id == id);
    placement.unwrap().offset_s
}

#[test]
fn create_open_close_and_recent() {
    let s = Setup::new();
    assert_eq!(s.session.current().unwrap(), None);
    assert!(s.session.create(&s.case_dir(), "  ").is_err());

    let view = s.session.create(&s.case_dir(), " First ").unwrap();
    assert_eq!(view.case.name, "First");
    assert!(!view.importing && !view.needs_import);
    assert_eq!(s.session.current().unwrap(), Some(view.clone()));
    assert!(s.session.create(&s.case_dir(), "Again").is_err());

    let other = s.root.path().join("other");
    s.session.create(&other, "Second").unwrap();
    let recent = s.session.recent();
    let names: Vec<_> = recent.iter().map(|r| r.recent.name.as_str()).collect();
    assert_eq!(names, ["Second", "First"]);
    assert!(recent.iter().all(|r| r.present));

    // Opening moves a case to the top without listing it twice.
    assert_eq!(s.session.open(&s.case_dir()).unwrap(), view);
    assert_eq!(s.session.recent()[0].recent.name, "First");
    assert_eq!(s.session.recent().len(), 2);

    fs::remove_dir_all(&other).unwrap();
    assert!(!s.session.recent()[1].present);
    assert!(s.session.open(&other).is_err());
    // A case that would not open leaves the open one open.
    assert_eq!(s.session.current().unwrap(), Some(view));
    assert_eq!(s.session.forget_recent(&other).unwrap().len(), 1);

    s.session.close();
    assert_eq!(s.session.current().unwrap(), None);
    assert!(s.session.remove_video("a").is_err());
}

#[test]
fn a_new_case_gets_its_own_folder() {
    let s = Setup::new();
    let view = s.session.create_in(s.root.path(), "March: stop?").unwrap();
    assert_eq!(view.dir, s.root.path().join("March stop"));
    assert_eq!(view.case.name, "March: stop?");
    assert!(s.session.create_in(s.root.path(), "March stop").is_err());
    assert!(s.session.create_in(s.root.path(), " / ").is_err());
}

#[test]
fn import_reports_progress_and_ends_with_the_synced_case() {
    let s = Setup::new();
    s.session.create(&s.case_dir(), "Test").unwrap();
    let events = s.import_all(s.clips());

    let stages: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            ImportEvent::Progress { stage, .. } => Some(*stage),
            _ => None,
        })
        .collect();
    for stage in ["fingerprint", "decode", "sync"] {
        assert!(stages.contains(&stage), "{stage}");
    }
    let Some(ImportEvent::Finished { view }) = events.last() else {
        panic!("ended with {:?}", events.last());
    };
    assert!(!view.importing && !view.needs_import);
    assert!((offset(view, "b") - 0.5).abs() < 0.03);
    for (id, file) in &view.files {
        assert!(file.present && !file.uses_copy, "{id}");
        assert_eq!(
            file.play_path,
            view.case.sources.iter().find(|s| s.id == *id).unwrap().path
        );
    }
    assert_eq!(s.session.current().unwrap().as_ref(), Some(view));

    // With nothing left to do it still ends, having reported no work.
    let again = s.import_all(Vec::new());
    assert_eq!(again, [ImportEvent::Finished { view: view.clone() }]);
}

#[test]
fn only_one_import_runs_and_the_case_is_not_changed_meanwhile() {
    let s = Setup::new();
    s.session.create(&s.case_dir(), "Test").unwrap();
    let clips = s.clips();
    let rx = s.import(clips);
    assert!(s.session.start_import(Vec::new(), |_| {}).is_err());
    assert!(s.session.remove_video("a").is_err());
    assert!(s.session.set_manual_offset("a", Some(1.0)).is_err());
    assert!(s.session.current().unwrap().unwrap().importing);

    s.session.cancel_import();
    let end = rx
        .iter()
        .find(|e| !matches!(e, ImportEvent::Progress { .. }));
    let Some(ImportEvent::Cancelled { view: Some(view) }) = end else {
        panic!("ended with {end:?}");
    };
    assert!(!view.importing && view.needs_import);
    assert_eq!(view.case.sources.len(), 2);

    // What was stopped can be carried on.
    let events = s.import_all(Vec::new());
    assert!(matches!(events.last(), Some(ImportEvent::Finished { .. })));
}

#[test]
fn closing_the_case_stops_its_import_quietly() {
    let s = Setup::new();
    s.session.create(&s.case_dir(), "Test").unwrap();
    let rx = s.import(s.clips());
    s.session.close();
    // The sender is dropped when the import thread ends.
    let ends = rx
        .iter()
        .filter(|e| !matches!(e, ImportEvent::Progress { .. }));
    assert_eq!(ends.count(), 0);

    let view = s.session.open(&s.case_dir()).unwrap();
    assert!(!view.importing && view.needs_import);
    assert!(matches!(
        s.import_all(Vec::new()).last(),
        Some(ImportEvent::Finished { .. })
    ));
}

#[test]
fn a_failed_import_says_why() {
    let s = Setup::new();
    s.session.create(&s.case_dir(), "Test").unwrap();
    let missing = s.root.path().join("missing.mp4");
    let events = s.import_all(vec![missing]);
    let [ImportEvent::Failed {
        message,
        view: Some(view),
    }] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert!(message.contains("missing.mp4"));
    assert!(view.case.sources.is_empty());

    s.session.close();
    assert!(s.session.start_import(Vec::new(), |_| {}).is_err());
}

#[test]
fn manual_offset_wall_clock_and_removal() {
    let s = Setup::new();
    s.imported();

    let view = s.session.set_manual_offset("b", Some(7.0)).unwrap();
    assert!(view.needs_import && view.case.sync.is_none());
    assert_eq!(view.case.manual_offsets["b"], 7.0);
    assert!(s.session.set_manual_offset("nope", Some(1.0)).is_err());
    assert!(s.session.set_manual_offset("b", Some(f64::NAN)).is_err());
    match s.import_all(Vec::new()).pop() {
        Some(ImportEvent::Finished { view }) => assert_eq!(offset(&view, "b"), 7.0),
        other => panic!("{other:?}"),
    }
    s.session.set_manual_offset("b", None).unwrap();
    match s.import_all(Vec::new()).pop() {
        Some(ImportEvent::Finished { view }) => assert!((offset(&view, "b") - 0.5).abs() < 0.03),
        other => panic!("{other:?}"),
    }

    let reading = |at: &str| ClockReading {
        source_id: "a".to_string(),
        local_s: 3.0,
        at: at.to_string(),
    };
    assert!(s
        .session
        .set_wall_clock(Some(reading("yesterday")))
        .is_err());
    let view = s
        .session
        .set_wall_clock(Some(reading("2024-05-06T07:08:09")))
        .unwrap();
    assert_eq!(
        view.case.wall_clock.as_ref().unwrap().at,
        "2024-05-06T07:08:09"
    );
    // A clock reading says nothing about where the videos sit.
    assert!(view.case.sync.is_some());
    assert!(s
        .session
        .set_wall_clock(None)
        .unwrap()
        .case
        .wall_clock
        .is_none());

    let view = s.session.remove_video("a").unwrap();
    assert_eq!(view.files.keys().collect::<Vec<_>>(), ["b"]);
    assert!(view.needs_import);
    assert!(s.root.path().join("a.mp4").is_file());
}

#[test]
fn a_moved_video_is_missing_until_found_again() {
    let s = Setup::new();
    s.imported();
    let from = s.root.path().join("a.mp4");
    let to = s.root.path().join("moved.mp4");
    fs::rename(&from, &to).unwrap();
    assert!(!s.session.current().unwrap().unwrap().files["a"].present);

    assert!(s
        .session
        .relocate_video("a", &s.root.path().join("b.mp4"))
        .is_err());
    let view = s.session.relocate_video("a", &to).unwrap();
    assert!(view.files["a"].present && !view.needs_import);
    assert_eq!(view.files["a"].play_path, to.canonicalize().unwrap());
}

#[test]
fn a_playback_copy_is_what_gets_shown_while_it_exists() {
    let s = Setup::new();
    let view = s.imported();
    let mut case = view.case.clone();
    let copy = plainview_core::case::PlaybackCopy {
        file_name: "a.mp4".to_string(),
        width: 160,
        height: 120,
        encoder: "test".to_string(),
        made: "2026-01-01T00:00:00Z".to_string(),
    };
    case.set_playback_copy("a", copy).unwrap();
    case.save(&s.case_dir()).unwrap();

    // On record but not on disk: the source is shown.
    let file = &s.session.current().unwrap().unwrap().files["a"];
    assert!(!file.uses_copy);

    let path: PathBuf = plainview_core::case::Case::playback_path(&s.case_dir(), "a.mp4");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"x").unwrap();
    let file = &s.session.current().unwrap().unwrap().files["a"];
    assert!(file.uses_copy);
    assert_eq!(file.play_path, path);
}

#[test]
fn ffmpeg_folder_setting_is_kept() {
    let s = Setup::new();
    assert_eq!(s.session.settings().ffmpeg_dir, None);
    let dir: &Path = s.root.path();
    // Not found there, but found on PATH, so the choice stands.
    let settings = s.session.set_ffmpeg_dir(Some(dir.to_path_buf())).unwrap();
    assert_eq!(settings.ffmpeg_dir.as_deref(), Some(dir));
    assert_eq!(s.session.settings(), settings);
    assert_eq!(s.session.set_ffmpeg_dir(None).unwrap().ffmpeg_dir, None);
}
