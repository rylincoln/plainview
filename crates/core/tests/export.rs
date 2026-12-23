use std::fs;
use std::path::{Path, PathBuf};

use plainview_core::case::{Case, SourceFile, WallClock};
use plainview_core::drift::DriftStatus;
use plainview_core::export::{document, export, flags_csv, wrap, Format, Stamp, What};
use plainview_core::media::ChannelChoice;
use plainview_core::pdf::COLUMNS;
use plainview_core::review::{quote_of, set_speaker, set_text};
use plainview_core::sync::{Placement, SyncQuality, SyncResult, Track};
use plainview_core::transcript::{Segment, Transcript, Word};
use plainview_core::Error;
use tempfile::{tempdir, TempDir};

fn source(dir: &Path, id: &str, duration_s: f64) -> SourceFile {
    SourceFile {
        id: id.to_string(),
        path: dir.join(format!("{id}.mp4")),
        file_name: format!("{id}.mp4"),
        size_bytes: 1234,
        modified_unix: 1_700_000_000,
        sha256: format!("{:064}", id.len()),
        duration_s,
        width: 1920,
        height: 1080,
        has_audio: true,
        channel: ChannelChoice::Mixed,
    }
}

fn placement(id: &str, offset_s: f64, track: &str) -> Placement {
    Placement {
        source_id: id.to_string(),
        offset_s,
        rate: 1.0,
        synced_via: None,
        confidence_z: None,
        quality: SyncQuality::Good,
        drift: Vec::new(),
        drift_status: DriftStatus::Steady,
        track_id: track.to_string(),
    }
}

fn track(ids: &[&str], offset_s: f64) -> Track {
    Track {
        id: ids[0].to_string(),
        source_ids: ids.iter().map(|id| id.to_string()).collect(),
        offset_s,
        rate: 1.0,
        loudness: String::new(),
    }
}

fn segment(from_s: usize, words: &[&str], confidence: f32) -> Segment {
    Segment {
        start_s: from_s as f64,
        end_s: (from_s + words.len()) as f64,
        text: words.join(" "),
        confidence,
        words: words
            .iter()
            .enumerate()
            .map(|(i, text)| Word {
                text: text.to_string(),
                start_s: (from_s + i) as f64,
                end_s: (from_s + i) as f64 + 0.5,
                p: confidence,
            })
            .collect(),
    }
}

fn machine(id: &str, segments: Vec<Segment>) -> Transcript {
    Transcript {
        schema_version: 1,
        source_id: id.to_string(),
        sha256: "a".repeat(64),
        model: "fake-model".to_string(),
        language: "en".to_string(),
        made: "2026-01-01T00:00:00Z".to_string(),
        done_samples: 16_000 * 300,
        complete: true,
        segments,
    }
}

struct Setup {
    root: TempDir,
}

impl Setup {
    fn dir(&self) -> PathBuf {
        self.root.path().join("case")
    }

    fn out(&self, name: &str) -> PathBuf {
        self.root.path().join("out").join(name)
    }

    /// A dash camera from the start, a camera in the car that carries the
    /// same sound from 10 s on, and a body camera with its own sound from
    /// 90 s on. The recorder's clock reads midnight 100 s in.
    fn new() -> Setup {
        let root = tempdir().unwrap();
        let setup = Setup { root };
        let dir = setup.dir();
        let videos = setup.root.path().join("out");
        fs::create_dir_all(&videos).unwrap();
        let mut case = Case::create(&dir, "Test case").unwrap();
        case.sources = vec![
            source(&videos, "dash", 300.0),
            source(&videos, "car", 300.0),
            source(&videos, "body", 100.0),
            source(&videos, "gone", 50.0),
        ];
        case.sync = Some(SyncResult {
            reference_id: "dash".to_string(),
            placements: vec![
                placement("dash", 0.0, "dash"),
                placement("car", 10.0, "dash"),
                placement("body", 90.0, "body"),
            ],
            tracks: vec![track(&["dash", "car"], 0.0), track(&["body"], 90.0)],
        });
        case.wall_clock = Some(WallClock {
            source_id: "dash".to_string(),
            local_s: 0.0,
            at: "2024-02-28T23:58:20".to_string(),
        });
        case.add_speaker("Officer").unwrap();
        case.add_speaker("Driver").unwrap();
        case.save(&dir).unwrap();

        machine(
            "dash",
            vec![
                segment(5, &["hello", "there."], 0.9),
                segment(100, &["stop", "the", "car."], 0.9),
                segment(105, &["what", "for?"], 0.9),
                segment(295, &["goodbye", "now."], 0.4),
            ],
        )
        .save(&dir)
        .unwrap();
        machine("body", vec![segment(12, &["licence", "please."], 0.9)])
            .save(&dir)
            .unwrap();
        set_speaker(&dir, "dash", &[2], Some("s1")).unwrap();
        set_speaker(&dir, "dash", &[5], Some("s2")).unwrap();

        // Flagged before the line is corrected.
        let quote = quote_of(&dir, "dash", 5).unwrap();
        let mut case = Case::open(&dir).unwrap();
        case.add_flag(
            "dash",
            105.0,
            "He said \"why\", twice,\nloudly",
            Some(quote),
        )
        .unwrap();
        case.add_flag("body", 12.5, "", None).unwrap();
        case.add_flag("gone", 7.0, "On a video since removed", None)
            .unwrap();
        case.sources.retain(|s| s.id != "gone");
        case.save(&dir).unwrap();
        set_text(&dir, "dash", 5, Some("What is this for?")).unwrap();
        setup
    }
}

fn stamp() -> Stamp {
    Stamp {
        app: "Viewer 1.2.3".to_string(),
        at: "2026-01-02T03:04:05Z".to_string(),
    }
}

fn rows(setup: &Setup, what: &What) -> Vec<String> {
    let rows = document(&setup.dir(), what, &stamp()).unwrap();
    for row in &rows {
        assert!(row.text.chars().count() <= COLUMNS, "{:?}", row.text);
    }
    rows.into_iter().map(|r| r.text).collect()
}

fn of(source_id: &str) -> What {
    What::Transcript {
        source_id: source_id.to_string(),
    }
}

fn has(rows: &[String], wanted: &str) {
    assert!(
        rows.iter().any(|r| r == wanted),
        "no row {wanted:?} in {rows:#?}"
    );
}

fn refused<T: std::fmt::Debug>(result: plainview_core::Result<T>) -> String {
    match result {
        Err(Error::Export(why)) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn text_is_wrapped_at_spaces_under_a_hanging_indent() {
    assert_eq!(wrap("0:00:01  ", "short"), ["0:00:01  short"]);
    let long = "word ".repeat(30);
    let rows = wrap("0:00:01  ", &long);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].len(), 9 + 15 * 5 - 1);
    assert!(rows[1].starts_with("         word"));
    assert!(rows.iter().all(|r| r.len() <= COLUMNS && !r.ends_with(' ')));

    // A word longer than a row is cut, and nothing of it is lost.
    let rows = wrap("> ", &format!("a {} b", "x".repeat(200)));
    assert!(rows.iter().all(|r| r.chars().count() <= COLUMNS));
    assert_eq!(rows.concat().matches('x').count(), 200);
    assert_eq!(wrap("Note: ", ""), ["Note:"]);
}

#[test]
fn a_transcript_names_its_recordings_and_times_lines_by_the_video_itself() {
    let setup = Setup::new();
    let rows = rows(&setup, &of("dash"));
    assert_eq!(rows[0], "Transcript of dash.mp4");
    has(&rows, "Case: Test case");
    for id in ["dash", "car", "body"] {
        has(&rows, &format!("  {id}.mp4"));
        has(&rows, &format!("    SHA-256 {:064}", id.len()));
    }
    has(&rows, "    Length 0:05:00");
    has(
        &rows,
        "Sound of dash.mp4 transcribed with speech model fake-model, language en.",
    );
    has(&rows, "Made 2026-01-02T03:04:05Z with Viewer 1.2.3.");
    let all = rows.join(" ");
    assert!(all.contains("made by a speech-recognition model"));
    assert!(all.contains("Lines marked * were corrected by a person."));
    assert!(all.contains("read off the picture of dash.mp4 at 0:00:00"));

    has(&rows, "0:00:05 [23:58:25]  hello there.");
    has(&rows, "0:01:40 [00:00:00]  Officer: stop the car.");
    has(&rows, "0:01:45 [00:00:05]* Driver: What is this for?");
    has(&rows, "0:04:55 [00:03:15]? goodbye now.");
    assert!(!all.contains("licence"));

    let body = self::rows(&setup, &of("body"));
    has(&body, "0:00:12 [00:00:02]  licence please.");
}

#[test]
fn a_video_that_shares_a_recording_gets_times_in_its_own_file() {
    let setup = Setup::new();
    let rows = rows(&setup, &of("car"));
    assert_eq!(rows[0], "Transcript of car.mp4");
    // Ten seconds less: this camera started ten seconds later.
    has(&rows, "0:01:30 [00:00:00]  Officer: stop the car.");
    has(&rows, "0:04:45 [00:03:15]? goodbye now.");
    let all = rows.join(" ");
    // Said before this camera was recording.
    assert!(!all.contains("hello there"));
    assert!(all.contains("same sound recording as dash.mp4"));
    assert!(all.contains("Sound of dash.mp4 transcribed"));
}

#[test]
fn a_transcript_without_a_clock_reading_or_that_is_unfinished_says_so() {
    let setup = Setup::new();
    let dir = setup.dir();
    let mut case = Case::open(&dir).unwrap();
    case.wall_clock = None;
    case.save(&dir).unwrap();
    let mut body = Transcript::open(&dir, "body").unwrap().unwrap();
    body.complete = false;
    body.done_samples = 16_000 * 60;
    body.save(&dir).unwrap();

    let rows = rows(&setup, &of("body"));
    has(&rows, "0:00:12  licence please.");
    assert!(rows
        .join(" ")
        .contains("NOT FINISHED: transcribed only as far as 0:01:00"));

    fs::remove_file(Transcript::path(&dir, "body")).unwrap();
    assert!(refused(document(&dir, &of("body"), &stamp())).contains("no transcript yet"));
    refused(document(&dir, &of("nobody"), &stamp()));
}

#[test]
fn all_recordings_are_put_in_the_order_things_were_said() {
    let setup = Setup::new();
    let rows = rows(&setup, &What::AllTranscripts);
    assert_eq!(rows[0], "Transcript of all recordings");
    let heard: Vec<&String> = rows
        .iter()
        .filter(|r| r.starts_with("0:") && r.contains(".mp4 at "))
        .collect();
    assert_eq!(
        heard,
        [
            "0:00:05 [23:58:25]  dash.mp4 at 0:00:05",
            "0:01:40 [00:00:00]  dash.mp4 at 0:01:40",
            "0:01:42 [00:00:02]  body.mp4 at 0:00:12",
            "0:01:45 [00:00:05]* dash.mp4 at 0:01:45",
            "0:04:55 [00:03:15]? dash.mp4 at 0:04:55",
        ]
    );
    has(&rows, "    Driver: What is this for?");
    has(&rows, "    licence please.");
    assert_eq!(
        rows.iter().filter(|r| r.starts_with("Sound of ")).count(),
        2
    );
}

#[test]
fn flags_are_listed_with_their_place_in_every_recording() {
    let setup = Setup::new();
    let rows = rows(&setup, &What::Flags);
    assert_eq!(rows[0], "Flagged moments");
    has(
        &rows,
        "    SHA-256 0000000000000000000000000000000000000000000000000000000000000004",
    );
    assert!(rows
        .join(" ")
        .contains("Notes are the reviewer's own words."));

    let at = |wanted: &str| rows.iter().position(|r| r == wanted).unwrap();
    // The body camera's flag comes first: its moment is the earlier.
    let first = at("1. 0:01:42.5 [00:00:02]");
    assert_eq!(rows[first + 1], "   Note: (none)");
    assert_eq!(
        rows[first + 2..first + 5],
        [
            "   In dash.mp4 at 0:01:42.5",
            "   In car.mp4 at 0:01:32.5",
            "   In body.mp4 at 0:00:12.5"
        ]
    );
    let second = at("2. 0:01:45.0 [00:00:05]");
    assert_eq!(rows[second + 1], "   Note: He said \"why\", twice, loudly");
    // Corrected after it was flagged, and quoted as corrected.
    assert_eq!(rows[second + 2], "   Quote*: What is this for?");
    assert_eq!(rows[second + 5], "   In body.mp4 at 0:00:15.0");

    let gone = at("Flags on recordings that are no longer in the case");
    assert!(gone > second);
    assert_eq!(rows[gone + 2], "3.");
    assert_eq!(rows[gone + 3], "   Note: On a video since removed");
    assert_eq!(
        rows[gone + 4],
        "   At 0:00:07.0 of the recording known to the case as gone."
    );
}

#[test]
fn the_flag_table_keeps_commas_quotes_and_line_breaks() {
    let setup = Setup::new();
    let csv = flags_csv(&setup.dir(), &stamp()).unwrap();
    assert!(csv.starts_with('\u{feff}'));
    assert!(csv.ends_with("\r\n"));
    assert!(csv.contains("# Case,Test case\r\n"));
    assert!(csv.contains(&format!(
        "# Recording,dash.mp4,SHA-256,{:064},Length,0:05:00\r\n",
        4
    )));
    assert!(csv.contains("# Made,2026-01-02T03:04:05Z,Viewer 1.2.3\r\n"));
    assert!(csv.contains(
        "Number,Time from start of earliest recording,Clock time,Note,Quote,\
         Quote corrected by a person,Position in dash.mp4,Position in car.mp4,\
         Position in body.mp4,Recording no longer in the case\r\n"
    ));
    assert!(csv.contains("1,0:01:42.5,2024-02-29 00:00:02,,,,0:01:42.5,0:01:32.5,0:00:12.5,\r\n"));
    assert!(csv.contains(
        "2,0:01:45.0,2024-02-29 00:00:05,\"He said \"\"why\"\", twice,\nloudly\",\
         What is this for?,yes,0:01:45.0,0:01:35.0,0:00:15.0,\r\n"
    ));
    assert!(csv.contains("3,,,On a video since removed,,,,,,gone at 0:00:07.0\r\n"));
}

#[test]
fn exports_are_written_where_asked_and_replace_what_was_there() {
    let setup = Setup::new();
    let dir = setup.dir();
    let to = setup.out("dash.txt");
    fs::write(&to, "old").unwrap();
    export(&dir, &of("dash"), Format::Text, &to, &stamp()).unwrap();
    let text = fs::read_to_string(&to).unwrap();
    assert_eq!(text, rows(&setup, &of("dash")).join("\n") + "\n");

    let pdf = setup.out("flags.pdf");
    export(&dir, &What::Flags, Format::Pdf, &pdf, &stamp()).unwrap();
    assert!(fs::read(&pdf).unwrap().starts_with(b"%PDF-1.4\n"));
    let csv = setup.out("flags.csv");
    export(&dir, &What::Flags, Format::Csv, &csv, &stamp()).unwrap();
    assert_eq!(
        fs::read_to_string(&csv).unwrap(),
        flags_csv(&dir, &stamp()).unwrap()
    );

    let mut left: Vec<String> = fs::read_dir(setup.out(""))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["dash.txt", "flags.csv", "flags.pdf"]);
}

#[test]
fn an_export_never_lands_on_a_video_or_in_the_case_folder() {
    let setup = Setup::new();
    let dir = setup.dir();
    let video = setup.out("dash.mp4");
    fs::write(&video, "the recording").unwrap();
    for format in [Format::Text, Format::Pdf] {
        let why = refused(export(&dir, &What::Flags, format, &video, &stamp()));
        assert!(why.contains("never written to"), "{why}");
    }
    // By another spelling of the same place, too.
    let roundabout = setup.out("..").join("out").join("dash.mp4");
    refused(export(
        &dir,
        &What::Flags,
        Format::Text,
        &roundabout,
        &stamp(),
    ));
    assert_eq!(fs::read_to_string(&video).unwrap(), "the recording");

    let inside = dir.join("transcripts").join("machine").join("dash.json");
    let before = fs::read(&inside).unwrap();
    refused(export(&dir, &What::Flags, Format::Text, &inside, &stamp()));
    refused(export(
        &dir,
        &What::Flags,
        Format::Text,
        &dir.join("flags.txt"),
        &stamp(),
    ));
    assert_eq!(fs::read(&inside).unwrap(), before);
    assert!(!dir.join("flags.txt").exists());

    // A table of a transcript is not offered.
    refused(export(
        &dir,
        &of("dash"),
        Format::Csv,
        &setup.out("x.csv"),
        &stamp(),
    ));
    assert!(matches!(
        export(
            &dir,
            &What::Flags,
            Format::Text,
            &setup.out("no/such/x.txt"),
            &stamp()
        ),
        Err(Error::Io { .. })
    ));
    assert_eq!(fs::read_dir(setup.out("")).unwrap().count(), 1);
}

#[test]
fn a_pdf_of_writing_it_cannot_show_is_refused_and_the_text_file_is_not() {
    let setup = Setup::new();
    let dir = setup.dir();
    set_text(&dir, "dash", 2, Some("Привет, señor.")).unwrap();
    let why = refused(export(
        &dir,
        &of("dash"),
        Format::Pdf,
        &setup.out("dash.pdf"),
        &stamp(),
    ));
    assert!(why.contains("'П'") && why.contains("text file"), "{why}");
    assert!(!setup.out("dash.pdf").exists());
    assert!(!setup.out("dash.pdf.part").exists());

    export(
        &dir,
        &of("dash"),
        Format::Text,
        &setup.out("dash.txt"),
        &stamp(),
    )
    .unwrap();
    assert!(fs::read_to_string(setup.out("dash.txt"))
        .unwrap()
        .contains("Officer: Привет, señor."));
}
