#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use common::{make_media, noise, AudioKind, MediaSpec};
use plainview_core::case::Case;
use plainview_core::wav;
use tempfile::{tempdir, TempDir};

/// A temp folder holding the clips, the case and the reference file of a test.
struct Setup {
    root: TempDir,
}

impl Setup {
    fn new() -> Self {
        Self {
            root: tempdir().unwrap(),
        }
    }

    fn case_dir(&self) -> PathBuf {
        self.root.path().join("case")
    }

    /// Two clips of one event, the second starting 20 s after the first.
    fn clips(&self) -> [PathBuf; 2] {
        let event = self.root.path().join("event.wav");
        wav::write(&event, &noise(120)).unwrap();
        [("a.mp4", 0.0), ("b.mp4", 20.0)].map(|(name, start_s)| {
            let audio = AudioKind::FromWav(event.clone(), start_s);
            let spec = MediaSpec {
                seconds: 90.0,
                audio,
            };
            make_media(self.root.path(), name, spec)
        })
    }

    fn sync(&self, videos: &[PathBuf]) -> Output {
        let mut cmd = cli("sync");
        cmd.arg("--case").arg(self.case_dir()).args(videos);
        cmd.output().unwrap()
    }

    /// A case with both clips synced.
    fn synced() -> Self {
        let s = Self::new();
        let out = s.sync(&s.clips());
        assert!(out.status.success(), "{}", stderr(&out));
        s
    }

    fn compare(&self, reference: &str, extra: &[&str]) -> Output {
        let path = self.root.path().join("sync.json");
        fs::write(&path, reference).unwrap();
        let mut cmd = cli("compare");
        cmd.arg("--case").arg(self.case_dir());
        cmd.arg("--reference").arg(path).args(extra);
        cmd.output().unwrap()
    }
}

fn cli(subcommand: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_plainview-cli"));
    cmd.arg(subcommand);
    cmd
}

/// A proof-of-concept `sync.json`, which has more fields than are read.
fn reference(cameras: &[(&str, f64)]) -> String {
    let cameras: Vec<_> = cameras
        .iter()
        .map(|&(file, offset)| serde_json::json!({"file": file, "offset": offset, "rate": 1.0}))
        .collect();
    serde_json::json!({"cameras": cameras, "other": true}).to_string()
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// The tab-separated columns of each line of standard output.
fn table(out: &Output) -> Vec<Vec<String>> {
    stdout(out)
        .lines()
        .map(|l| l.split('\t').map(str::to_string).collect())
        .collect()
}

/// The last column of the line for `file`.
fn verdict(out: &Output, file: &str) -> String {
    let rows = table(out);
    let row = rows.iter().find(|r| r[0] == file).expect("a line per file");
    row.last().unwrap().clone()
}

#[test]
fn sync_prints_a_line_per_source_and_exits_zero() {
    let s = Setup::new();
    let out = s.sync(&s.clips());
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));

    let rows = table(&out);
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert_eq!(
        rows[0],
        [
            "file",
            "offset_s",
            "rate",
            "synced_via",
            "confidence_z",
            "quality",
            "drift",
            "track"
        ]
    );
    assert_eq!(
        rows[1],
        ["a.mp4", "0.000", "1.000000", "-", "-", "good", "steady", "a"]
    );
    let b = &rows[2];
    assert_eq!(b[0], "b.mp4");
    let decimals = |v: &str| v.split_once('.').map_or(0, |(_, d)| d.len());
    assert!((b[1].parse::<f64>().unwrap() - 20.0).abs() < 0.03);
    assert_eq!(
        (decimals(&b[1]), decimals(&b[2]), decimals(&b[4])),
        (3, 6, 1)
    );
    assert_eq!(
        (b[3].as_str(), b[5].as_str(), b[7].as_str()),
        ("a", "good", "b")
    );
    assert!(["steady", "fitted", "unstable", "too_short"].contains(&b[6].as_str()));
    // Progress is kept off standard output.
    assert!(stderr(&out).contains("decode b"), "{}", stderr(&out));
}

#[test]
fn compare_passes_within_tolerance() {
    let s = Setup::synced();
    let out = s.compare(&reference(&[("a.mp4", 0.0), ("b.mp4", 20.0)]), &[]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    assert_eq!(table(&out).len(), 2);
    assert_eq!(verdict(&out, "a.mp4"), "ok");
    assert_eq!(verdict(&out, "b.mp4"), "ok");
}

#[test]
fn compare_fails_outside_tolerance() {
    let s = Setup::synced();
    let off = reference(&[("a.mp4", 0.0), ("b.mp4", 21.0)]);
    let out = s.compare(&off, &[]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(verdict(&out, "a.mp4"), "ok");
    assert_eq!(verdict(&out, "b.mp4"), "FAIL");
    let rows = table(&out);
    assert_eq!(rows[1][1], "21.000");
    assert!((rows[1][3].parse::<f64>().unwrap() + 1.0).abs() < 0.03);

    let out = s.compare(&off, &["--tolerance", "1.5"]);
    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
}

#[test]
fn compare_fails_on_unmatched_camera() {
    let s = Setup::synced();
    let extra = reference(&[("a.mp4", 0.0), ("b.mp4", 20.0), ("c.mp4", 0.0)]);
    let out = s.compare(&extra, &[]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(verdict(&out, "c.mp4"), "FAIL");
    assert_eq!(verdict(&out, "b.mp4"), "ok");

    let out = s.compare(&reference(&[("a.mp4", 0.0)]), &[]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(verdict(&out, "b.mp4"), "FAIL");
}

#[test]
fn compare_fails_without_a_sync() {
    let s = Setup::new();
    Case::create(&s.case_dir(), "case").unwrap();
    let out = s.compare(&reference(&[]), &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("no sync"), "{}", stderr(&out));
}

#[test]
fn compare_reports_a_bad_reference_file() {
    let s = Setup::new();
    Case::create(&s.case_dir(), "case").unwrap();
    for bad in ["not json", "{}", r#"{"cameras": [{"file": "a.mp4"}]}"#] {
        let out = s.compare(bad, &[]);
        assert_eq!(out.status.code(), Some(1), "{bad}");
        assert!(stderr(&out).contains("sync.json"), "{}", stderr(&out));
    }

    let missing = s.root.path().join("missing.json");
    let mut cmd = cli("compare");
    cmd.arg("--case").arg(s.case_dir());
    let out = cmd.arg("--reference").arg(&missing).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("missing.json"), "{}", stderr(&out));
}

#[test]
fn missing_video_exits_one_with_path() {
    let s = Setup::new();
    let missing = s.root.path().join("missing.mp4");
    let out = s.sync(std::slice::from_ref(&missing));
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).is_empty());
    assert!(
        stderr(&out).contains(missing.to_str().unwrap()),
        "{}",
        stderr(&out)
    );
}
