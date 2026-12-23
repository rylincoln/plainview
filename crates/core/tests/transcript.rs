mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use common::{make_media, noise, AudioKind, MediaSpec};
use plainview_core::case::Case;
use plainview_core::media::Tools;
use plainview_core::pipeline::{forget_source, import_and_sync};
use plainview_core::review::{lines_of, set_text, Reviewed};
use plainview_core::transcript::{
    hear, keep, loudest_windows, next_job, progress_of, quietest, transcribe_until, Heard, Segment,
    Transcriber, Transcript, Word,
};
use plainview_core::{wav, Error, SR};
use tempfile::{tempdir, TempDir};

/// Says one word a second for as long as the audio lasts, each word naming
/// its second within the piece, and notes what it was asked.
struct Counter {
    model: String,
    asked: Vec<(usize, Option<String>)>,
    /// Gives up, as if stopped, when asked for this piece (counting from 0).
    stop_at: Option<usize>,
    /// How many stretches it was asked to name the language of.
    judged: usize,
}

impl Counter {
    fn new(model: &str) -> Self {
        Counter {
            model: model.to_string(),
            asked: Vec::new(),
            stop_at: None,
            judged: 0,
        }
    }
}

impl Transcriber for Counter {
    fn model(&self) -> &str {
        &self.model
    }

    /// Names Welsh for a quiet stretch, as a real model may, and Spanish
    /// with less certainty for a loud one.
    fn languages(&mut self, samples: &[i16]) -> plainview_core::Result<Vec<(String, f32)>> {
        self.judged += 1;
        let loud = samples.iter().any(|s| s.unsigned_abs() > 100);
        Ok(if loud {
            vec![("es".to_string(), 0.6), ("en".to_string(), 0.3)]
        } else {
            vec![("cy".to_string(), 0.9)]
        })
    }

    fn hear(
        &mut self,
        samples: &[i16],
        language: Option<&str>,
        cancel: &AtomicBool,
    ) -> plainview_core::Result<Heard> {
        if self.stop_at == Some(self.asked.len()) || cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        self.asked
            .push((samples.len(), language.map(str::to_string)));
        let seconds = samples.len() / SR as usize;
        let words: Vec<Word> = (0..seconds)
            .map(|i| Word {
                text: format!("w{i}"),
                start_s: i as f64,
                end_s: i as f64 + 0.5,
                p: 0.9,
            })
            .collect();
        Ok(Heard {
            language: language.unwrap_or("en").to_string(),
            segments: vec![Segment {
                start_s: 0.0,
                // Past the end, as a model's last segment may be.
                end_s: seconds as f64 + 5.0,
                text: "counted".to_string(),
                confidence: 0.9,
                words,
            }],
        })
    }
}

/// Noise of `seconds`, silent for one second from each of `quiet_at`.
fn audio(seconds: usize, quiet_at: &[usize]) -> Vec<i16> {
    let mut samples = noise(seconds);
    for &at in quiet_at {
        samples[at * SR as usize..(at + 1) * SR as usize].fill(0);
    }
    samples
}

struct Setup {
    root: TempDir,
}

impl Setup {
    /// A synced case of one video with the given audio.
    fn new(samples: &[i16]) -> Self {
        let root = tempdir().unwrap();
        let setup = Setup { root };
        setup.add("a.mp4", samples);
        setup
    }

    fn dir(&self) -> PathBuf {
        self.root.path().join("case")
    }

    fn add(&self, name: &str, samples: &[i16]) {
        let wav_path = self.root.path().join(format!("{name}.wav"));
        wav::write(&wav_path, samples).unwrap();
        let spec = MediaSpec {
            seconds: samples.len() as f64 / f64::from(SR),
            audio: AudioKind::FromWav(wav_path, 0.0),
        };
        let video = make_media(self.root.path(), name, spec);
        let tools = Tools::locate(None).unwrap();
        import_and_sync(&self.dir(), &[video], &tools, &mut |_| {}).unwrap();
    }
}

fn run(dir: &Path, counter: &mut Counter) -> plainview_core::Result<()> {
    transcribe_until(dir, counter, &mut |_| {}, &AtomicBool::new(false))
}

#[test]
fn the_quietest_moment_is_found() {
    let mut level = vec![5.0_f32; 100];
    level[40..50].fill(1.0);
    level[70..80].fill(1.0);
    assert_eq!(quietest(&level, 10), 45);
    assert_eq!(quietest(&level, 4), 42);
    assert_eq!(quietest(&[1.0, 2.0], 10), 1);
}

#[test]
fn the_loudest_stretches_are_found_without_overlap() {
    let mut levels = vec![1.0_f32; 100];
    levels[20..30].fill(9.0);
    levels[60..70].fill(5.0);
    assert_eq!(loudest_windows(&levels, 10, 2), [20, 60]);
    // A third must keep clear of the first two.
    let third = loudest_windows(&levels, 10, 3)[2];
    assert!(third.abs_diff(20) >= 10 && third.abs_diff(60) >= 10);
    assert_eq!(loudest_windows(&levels[..5], 10, 3), [0]);
    assert_eq!(loudest_windows(&levels, 40, 9).len(), 2);
}

#[test]
fn the_language_is_judged_from_the_loud_parts_not_a_silent_start() {
    // Two minutes of a faint hiss, then three of sound.
    let mut samples: Vec<i16> = noise(120).iter().map(|s| s / 1000).collect();
    samples.extend(noise(180));
    let setup = Setup::new(&samples);
    let dir = setup.dir();
    let mut counter = Counter::new("fake-1");
    run(&dir, &mut counter).unwrap();
    assert_eq!(counter.judged, 5);
    assert_eq!(counter.asked[0].1.as_deref(), Some("es"));
    assert_eq!(Transcript::open(&dir, "a").unwrap().unwrap().language, "es");

    // A language the reviewer has named is not judged at all.
    let mut case = Case::open(&dir).unwrap();
    case.set_language(Some("en")).unwrap();
    case.save(&dir).unwrap();
    Transcript::remove(&dir, "a").unwrap();
    let mut counter = Counter::new("fake-1");
    run(&dir, &mut counter).unwrap();
    assert_eq!(
        (counter.judged, counter.asked[0].1.as_deref()),
        (0, Some("en"))
    );
}

#[test]
fn a_short_recording_is_one_piece_with_times_kept_inside_it() {
    let setup = Setup::new(&noise(20));
    let dir = setup.dir();
    assert_eq!(progress_of(&dir).unwrap()[0].done_s, 0.0);

    let mut counter = Counter::new("fake-1");
    let mut seen = Vec::new();
    transcribe_until(
        &dir,
        &mut counter,
        &mut |p| seen.push(p.to_vec()),
        &AtomicBool::new(false),
    )
    .unwrap();

    let t = Transcript::open(&dir, "a").unwrap().unwrap();
    assert!(t.complete);
    assert_eq!((t.model.as_str(), t.language.as_str()), ("fake-1", "es"));
    assert_eq!(t.segments.len(), 1);
    let total_s = t.done_samples as f64 / f64::from(SR);
    assert!((total_s - 20.0).abs() < 0.2, "{total_s}");
    assert_eq!(t.segments[0].end_s, total_s);
    assert_eq!(t.segments[0].words[3].start_s, 3.0);
    assert_eq!(seen.len(), 1);
    assert!(seen[0][0].complete);

    // Nothing is left to do, and nothing is asked of the model again.
    assert_eq!(next_job(&dir, "fake-1").unwrap(), None);
    run(&dir, &mut counter).unwrap();
    assert_eq!(counter.asked.len(), 1);
    // Not even with another model: a finished transcript stands.
    assert_eq!(next_job(&dir, "fake-2").unwrap(), None);
}

#[test]
fn a_long_recording_is_cut_at_quiet_moments_and_resumed() {
    // Quiet at 4:50 and 10:05; a piece is about five minutes.
    let setup = Setup::new(&audio(700, &[290, 605]));
    let dir = setup.dir();
    let sr = SR as usize;

    let mut counter = Counter::new("fake-1");
    counter.stop_at = Some(1);
    assert!(matches!(run(&dir, &mut counter), Err(Error::Cancelled)));
    let t = Transcript::open(&dir, "a").unwrap().unwrap();
    assert!(!t.complete);
    let first_cut = t.done_samples as usize;
    assert!((290 * sr..=291 * sr).contains(&first_cut), "{first_cut}");
    let progress = &progress_of(&dir).unwrap()[0];
    assert!(!progress.complete && (progress.done_s - 290.5).abs() < 0.5);

    // A new run carries on from the cut, in the language already found.
    let mut counter = Counter::new("fake-1");
    run(&dir, &mut counter).unwrap();
    assert_eq!(counter.asked.len(), 2);
    assert_eq!(counter.asked[0].1.as_deref(), Some("es"));
    // The language was found once, by the first run, and not again.
    assert_eq!(counter.judged, 0);
    let t = Transcript::open(&dir, "a").unwrap().unwrap();
    assert!(t.complete);
    assert_eq!(t.segments.len(), 3);
    let second_cut = first_cut + counter.asked[0].0;
    assert!((605 * sr..=606 * sr).contains(&second_cut), "{second_cut}");
    // The second piece's words are placed after the first cut.
    let word = &t.segments[1].words[2];
    assert!((word.start_s - (first_cut as f64 / f64::from(SR) + 2.0)).abs() < 1e-9);
    // Segments run in order and none passes the end of its piece.
    assert!(t.segments[1].end_s <= second_cut as f64 / f64::from(SR));
    assert!(t.segments.windows(2).all(|w| w[0].end_s <= w[1].start_s));
}

#[test]
fn unfinished_work_is_begun_again_for_another_model_or_language() {
    let setup = Setup::new(&audio(700, &[290, 605]));
    let dir = setup.dir();
    let mut counter = Counter::new("fake-1");
    counter.stop_at = Some(1);
    let _ = run(&dir, &mut counter);

    assert_ne!(next_job(&dir, "fake-1").unwrap().unwrap().start, 0);
    assert_eq!(next_job(&dir, "fake-2").unwrap().unwrap().start, 0);

    let mut case = Case::open(&dir).unwrap();
    assert!(case.set_language(Some("English")).is_err());
    case.set_language(Some("fr")).unwrap();
    case.save(&dir).unwrap();
    let job = next_job(&dir, "fake-1").unwrap().unwrap();
    assert_eq!((job.start, job.language.as_deref()), (0, Some("fr")));

    let mut counter = Counter::new("fake-1");
    run(&dir, &mut counter).unwrap();
    let t = Transcript::open(&dir, "a").unwrap().unwrap();
    assert_eq!(t.language, "fr");
    assert_eq!(t.segments.len(), 3);
    assert_eq!(Case::open(&dir).unwrap().language.as_deref(), Some("fr"));
}

#[test]
fn a_piece_is_not_kept_once_its_source_has_gone() {
    let setup = Setup::new(&noise(20));
    // Other audio, so that it is a track of its own.
    let other: Vec<i16> = noise(21).into_iter().rev().collect();
    setup.add("b.mp4", &other);
    let dir = setup.dir();
    let mut counter = Counter::new("fake-1");

    let job = next_job(&dir, "fake-1").unwrap().unwrap();
    let heard = hear(&dir, &job, &mut counter, &AtomicBool::new(false)).unwrap();
    forget_source(&dir, &job.source_id).unwrap();
    assert!(!keep(&dir, &job, heard, "fake-1").unwrap());
    assert!(Transcript::open(&dir, &job.source_id).unwrap().is_none());
}

#[test]
fn removing_a_source_removes_its_transcript() {
    let setup = Setup::new(&noise(20));
    // Other audio, so that it is a track of its own.
    let other: Vec<i16> = noise(21).into_iter().rev().collect();
    setup.add("b.mp4", &other);
    let dir = setup.dir();
    run(&dir, &mut Counter::new("fake-1")).unwrap();
    assert!(Transcript::path(&dir, "a").is_file());
    assert!(Transcript::path(&dir, "b").is_file());

    set_text(&dir, "a", 0, Some("Corrected.")).unwrap();
    set_text(&dir, "b", 0, Some("Corrected.")).unwrap();

    forget_source(&dir, "a").unwrap();
    assert!(!Transcript::path(&dir, "a").exists());
    assert!(Transcript::path(&dir, "b").is_file());
    // The reviewer's work on it is put out of use, never deleted.
    assert!(Reviewed::open(&dir, "a").unwrap().is_none());
    assert_eq!(set_aside(&dir), 1);
    assert!(Reviewed::open(&dir, "b").unwrap().is_some());
}

/// How many files of reviewer's work have been set aside in the case.
fn set_aside(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("transcripts").join("reviewed"))
        .unwrap()
        .filter(|e| {
            let name = e.as_ref().unwrap().file_name();
            name.to_string_lossy().ends_with(".set-aside.json")
        })
        .count()
}

#[test]
fn corrections_are_set_aside_when_the_transcript_is_begun_again() {
    let setup = Setup::new(&audio(700, &[290, 605]));
    let dir = setup.dir();
    let mut counter = Counter::new("fake-1");
    counter.stop_at = Some(1);
    let _ = run(&dir, &mut counter);
    set_text(&dir, "a", 0, Some("Corrected.")).unwrap();

    // Carrying on with the same model leaves them be.
    let mut counter = Counter::new("fake-1");
    counter.stop_at = Some(1);
    let _ = run(&dir, &mut counter);
    assert!(lines_of(&dir, "a").unwrap()[0].edited);
    assert_eq!(set_aside(&dir), 0);

    // Another model begins again, with words of its own.
    run(&dir, &mut Counter::new("fake-2")).unwrap();
    assert!(Reviewed::open(&dir, "a").unwrap().is_none());
    assert!(lines_of(&dir, "a").unwrap().iter().all(|l| !l.edited));
    assert_eq!(set_aside(&dir), 1);
}

#[test]
fn of_sources_that_share_audio_the_one_with_corrections_is_kept() {
    let shared = noise(30);
    let setup = Setup::new(&shared);
    setup.add("b.mp4", &shared);
    let dir = setup.dir();
    run(&dir, &mut Counter::new("fake-1")).unwrap();
    let lead = progress_of(&dir).unwrap()[0].source_id.clone();
    let other = if lead == "a" { "b" } else { "a" };

    // As if the other had been a track of its own, transcribed and corrected,
    // before the two were found to be one recording.
    let case = Case::open(&dir).unwrap();
    let mut transcript = Transcript::open(&dir, &lead).unwrap().unwrap();
    transcript.source_id = other.to_string();
    transcript.sha256 = case
        .sources
        .iter()
        .find(|s| s.id == other)
        .unwrap()
        .sha256
        .clone();
    transcript.save(&dir).unwrap();
    assert_eq!(progress_of(&dir).unwrap()[0].source_id, lead);

    set_text(&dir, other, 0, Some("Corrected.")).unwrap();
    let progress = progress_of(&dir).unwrap();
    assert_eq!(progress.len(), 1);
    assert_eq!(progress[0].source_id, other);
    assert!(progress[0].complete);
    assert!(next_job(&dir, "fake-1").unwrap().is_none());
}

#[test]
fn sources_that_share_audio_are_transcribed_once() {
    let shared = noise(30);
    let setup = Setup::new(&shared);
    setup.add("b.mp4", &shared);
    let dir = setup.dir();
    let case = Case::open(&dir).unwrap();
    assert_eq!(case.sync.unwrap().tracks.len(), 1);

    let mut counter = Counter::new("fake-1");
    run(&dir, &mut counter).unwrap();
    assert_eq!(counter.asked.len(), 1);
    assert_eq!(progress_of(&dir).unwrap().len(), 1);
}

#[test]
fn a_transcript_that_cannot_be_trusted_is_refused() {
    let setup = Setup::new(&noise(20));
    let dir = setup.dir();
    run(&dir, &mut Counter::new("fake-1")).unwrap();
    let path = Transcript::path(&dir, "a");
    let text = std::fs::read_to_string(&path).unwrap();

    std::fs::write(
        &path,
        text.replace("\"schema_version\": 1", "\"schema_version\": 2"),
    )
    .unwrap();
    assert!(matches!(
        Transcript::open(&dir, "a"),
        Err(Error::BadCase(_))
    ));
    std::fs::write(
        &path,
        text.replace("\"source_id\": \"a\"", "\"source_id\": \"b\""),
    )
    .unwrap();
    assert!(matches!(
        Transcript::open(&dir, "a"),
        Err(Error::BadCase(_))
    ));
    assert!(matches!(
        Transcript::open(&dir, "../a"),
        Err(Error::BadCase(_))
    ));
}
