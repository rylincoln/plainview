//! The case that is open and the import that is running, if any. Nothing here
//! depends on the window, so it can be tested without one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use plainview_core::case::Case;
use plainview_core::export::{export, Format, Stamp, What};
use plainview_core::media::Tools;
use plainview_core::pipeline::{
    drop_playback_copy, forget_source, import_and_sync_until, make_playback_copy, relocate_source,
    Progress, Stage,
};
use plainview_core::playback::{make_test_clip, pick_encoder, TestClip};
use plainview_core::review::{self, forget as forget_transcript, Aside, Line, Weighed};
use plainview_core::transcript::{hear, keep, next_job, progress_of, TrackProgress, Transcriber};
use plainview_core::Error;
use serde::{Deserialize, Serialize};

use crate::models::{self, Model, ModelView};
use crate::store::{Recent, Settings, Store};
use crate::update::{self, Computer, Update};

/// What a command answers: a value, or a message to show.
pub type Res<T> = Result<T, String>;

/// Progress within one step is passed on no more often than this.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

const BUSY: &str = "Wait for the import to finish or stop it first.";

/// A case as the window sees it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CaseView {
    pub dir: PathBuf,
    pub case: Case,
    /// By source id.
    pub files: BTreeMap<String, FileView>,
    pub importing: bool,
    /// Whether an import would have work to do.
    pub needs_import: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FileView {
    /// Whether the source video is where the case says.
    pub present: bool,
    /// The file to show: the playback copy if there is one, else the source.
    pub play_path: PathBuf,
    pub uses_copy: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecentView {
    #[serde(flatten)]
    pub recent: Recent,
    /// Whether there is still a case in that folder.
    pub present: bool,
}

/// A clock time read off a frame.
#[derive(Clone, Debug, Deserialize)]
pub struct ClockReading {
    pub source_id: String,
    pub local_s: f64,
    pub at: String,
}

/// What came of putting set-aside work back on a transcript.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PutBack {
    /// What went back and what did not.
    pub done: Weighed,
    /// The transcript's lines as they now are.
    pub lines: Vec<Line>,
}

/// A flag's quote as it reads now.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QuoteView {
    pub text: String,
    /// Whether any of it is a person's correction.
    pub corrected: bool,
}

/// What an import reports while it runs and as it ends.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportEvent {
    Progress {
        stage: &'static str,
        source_id: Option<String>,
        done: u64,
        total: u64,
    },
    Finished {
        view: CaseView,
    },
    Cancelled {
        view: Option<CaseView>,
    },
    Failed {
        message: String,
        view: Option<CaseView>,
    },
}

/// How far the transcripts of the open case have come.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpeechView {
    /// Whether transcription is running for this case.
    pub running: bool,
    /// One entry for each audio track.
    pub tracks: Vec<TrackProgress>,
}

/// What transcription reports while it runs and as it ends.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpeechEvent {
    /// The model is being loaded, which can take some seconds.
    Loading,
    /// Another piece of the transcript of `source_id` has been saved.
    Progress {
        source_id: String,
        tracks: Vec<TrackProgress>,
    },
    Finished {
        tracks: Vec<TrackProgress>,
    },
    Stopped,
    Failed {
        message: String,
    },
}

/// Makes the model that will transcribe; run on the transcribing thread,
/// since loading one takes a while.
pub type LoadModel = Box<dyn FnOnce() -> plainview_core::Result<Box<dyn Transcriber>> + Send>;

/// While the case cannot be written to, or has no sync to go by,
/// transcription looks again this often.
const SPEECH_WAIT: Duration = Duration::from_millis(200);
/// How often, and how long apart, a change to a transcript is tried again
/// while transcription may be saving a piece.
const REVIEW_TRIES: u32 = 40;
const REVIEW_WAIT: Duration = Duration::from_millis(25);

/// The generated clips of the playback self-test.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SelfTestSet {
    /// The ffmpeg encoder that made them.
    pub encoder: String,
    pub clips: Vec<SelfTestClip>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SelfTestClip {
    pub id: String,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    /// Where the clip starts on the test's timeline.
    pub offset_s: f64,
    pub duration_s: f64,
}

/// Sizes and starts of the self-test clips: four cameras of different shapes
/// that began at different times.
const SELF_TEST_CLIPS: [(u32, u32, f64); 4] = [
    (1280, 720, 0.0),
    (704, 480, 2.5),
    (640, 480, 5.0),
    (1920, 1080, 7.5),
];
const SELF_TEST_CLIP_S: f64 = 60.0;

#[derive(Default)]
struct State {
    open: Option<PathBuf>,
    /// The case that is being changed and the flag that stops the work. It
    /// stays until the work has really ended, so that no two ever write one
    /// case.
    import: Option<(PathBuf, Arc<AtomicBool>)>,
    /// The case being transcribed and the flag that stops it. Transcription
    /// runs beside other work and takes the claim only to save each piece.
    speech: Option<(PathBuf, Arc<AtomicBool>)>,
    /// The model being fetched and the flag that stops it.
    download: Option<(&'static str, Arc<AtomicBool>)>,
}

/// The sole right to change the open case, held for as long as this lives.
/// Every change to a case is made under one, long or short.
struct Claim {
    state: Arc<Mutex<State>>,
    dir: PathBuf,
    cancel: Arc<AtomicBool>,
}

impl Drop for Claim {
    fn drop(&mut self) {
        // A poisoned lock still has to let go of the case.
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.import = None;
    }
}

#[derive(Clone)]
pub struct Session {
    store: Store,
    state: Arc<Mutex<State>>,
    /// The folder of ffmpeg and ffprobe that came with the app, if any.
    bundled_tools: Option<PathBuf>,
}

impl Session {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            state: Arc::default(),
            bundled_tools: None,
        }
    }

    /// Has ffmpeg and ffprobe looked for in `dir`, after the folder chosen
    /// in the settings and before the rest of the computer.
    pub fn with_bundled_tools(mut self, dir: PathBuf) -> Self {
        self.bundled_tools = Some(dir);
        self
    }

    pub fn recent(&self) -> Vec<RecentView> {
        let present = |r: &Recent| r.dir.join("case.json").is_file();
        self.store
            .recent()
            .into_iter()
            .map(|recent| RecentView {
                present: present(&recent),
                recent,
            })
            .collect()
    }

    pub fn forget_recent(&self, dir: &Path) -> Res<Vec<RecentView>> {
        self.store.forget_recent(dir).map_err(|e| e.to_string())?;
        Ok(self.recent())
    }

    /// Starts a case in `dir` and opens it.
    pub fn create(&self, dir: &Path, name: &str) -> Res<CaseView> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the case a name.".to_string());
        }
        Case::create(dir, name).map_err(message)?;
        self.open(dir)
    }

    /// Starts a case in a new folder inside `parent`, named after the case,
    /// and opens it. A new folder can never hold the videos themselves, which
    /// a case folder must not.
    pub fn create_in(&self, parent: &Path, name: &str) -> Res<CaseView> {
        let folder = folder_name(name);
        if folder.is_empty() {
            return Err("Give the case a name.".to_string());
        }
        let dir = parent.join(folder);
        if dir.exists() {
            return Err(format!(
                "There is already something at {}. Choose another name or place.",
                dir.display()
            ));
        }
        self.create(&dir, name)
    }

    /// Opens the case in `dir` in place of the one that is open.
    pub fn open(&self, dir: &Path) -> Res<CaseView> {
        let case = Case::open(dir).map_err(message)?;
        self.close();
        self.state().open = Some(dir.to_path_buf());
        // Only a convenience: the case is open whether or not this is kept.
        let _ = self.store.touch_recent(dir, &case.name);
        self.view_of(dir)
    }

    /// Closes the open case, stopping its import.
    pub fn close(&self) {
        let mut state = self.state();
        for (dir, cancel) in state.import.iter().chain(&state.speech) {
            if state.open.as_ref() == Some(dir) {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        state.open = None;
    }

    pub fn current(&self) -> Res<Option<CaseView>> {
        let open = self.state().open.clone();
        open.map(|dir| self.view_of(&dir)).transpose()
    }

    /// Adds videos to the open case and brings it up to date in the
    /// background; with no videos it carries on where an earlier import
    /// stopped. `emit` is called from that thread, last of all with how it
    /// ended, unless the case has been closed by then.
    pub fn start_import(
        &self,
        add: Vec<PathBuf>,
        emit: impl Fn(ImportEvent) + Send + 'static,
    ) -> Res<()> {
        let tools = self.tools()?;
        let claim = self.claim()?;
        let session = self.clone();
        thread::spawn(move || {
            let mut last: Option<(Stage, Option<String>, Instant)> = None;
            let mut report = |p: Progress| {
                let same_step = last.as_ref().is_some_and(|(stage, id, _)| {
                    *stage == p.stage && id.as_deref() == p.source_id
                });
                let recent = last
                    .as_ref()
                    .is_some_and(|(.., at)| at.elapsed() < PROGRESS_EVERY);
                if same_step && recent && p.done < p.total {
                    return;
                }
                last = Some((p.stage, p.source_id.map(str::to_string), Instant::now()));
                emit(ImportEvent::Progress {
                    stage: stage_name(p.stage),
                    source_id: p.source_id.map(str::to_string),
                    done: p.done,
                    total: p.total,
                });
            };
            let result =
                import_and_sync_until(&claim.dir, &add, &tools, &mut report, &claim.cancel);
            let dir = claim.dir.clone();
            drop(claim);
            if session.state().open.as_deref() != Some(&dir) {
                return;
            }
            let view = session.view_of(&dir);
            emit(match (result, view) {
                (Ok(_), Ok(view)) => ImportEvent::Finished { view },
                (Ok(_), Err(message)) => ImportEvent::Failed {
                    message,
                    view: None,
                },
                (Err(Error::Cancelled), view) => ImportEvent::Cancelled { view: view.ok() },
                (Err(e), view) => ImportEvent::Failed {
                    message: message(e),
                    view: view.ok(),
                },
            });
        });
        Ok(())
    }

    /// Asks the running import to stop after the step it is on.
    pub fn cancel_import(&self) {
        if let Some((_, cancel)) = &self.state().import {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Takes a video out of the open case. The video itself is left alone.
    pub fn remove_video(&self, id: &str) -> Res<CaseView> {
        let claim = self.claim()?;
        forget_source(&claim.dir, id).map_err(message)?;
        self.view_after(claim)
    }

    /// Places a video by hand, `offset_s` seconds after the first video's
    /// start, or gives it back its measured place.
    pub fn set_manual_offset(&self, id: &str, offset_s: Option<f64>) -> Res<CaseView> {
        self.change(|case| match offset_s {
            Some(offset_s) => case.set_manual_offset(id, offset_s),
            None => {
                case.clear_manual_offset(id);
                Ok(())
            }
        })
    }

    pub fn set_wall_clock(&self, reading: Option<ClockReading>) -> Res<CaseView> {
        self.change(|case| match &reading {
            Some(r) => case.set_wall_clock(&r.source_id, r.local_s, &r.at),
            None => {
                case.wall_clock = None;
                Ok(())
            }
        })
    }

    /// Points a video of the open case at the file `path`, which must have
    /// the same fingerprint.
    pub fn relocate_video(&self, id: &str, path: &Path) -> Res<CaseView> {
        let claim = self.claim()?;
        relocate_source(&claim.dir, id, path, &mut |_, _| {}).map_err(message)?;
        self.view_after(claim)
    }

    /// Makes a playback copy of a video of the open case, no taller than
    /// `max_height` lines if that is given. `progress` goes from 0 to 1. It
    /// counts as an import: nothing else changes the case meanwhile, and
    /// [`Session::cancel_import`] stops it.
    pub fn make_playback_copy(
        &self,
        id: &str,
        max_height: Option<u32>,
        progress: &mut dyn FnMut(f64),
    ) -> Res<CaseView> {
        let tools = self.tools()?;
        let claim = self.claim()?;
        make_playback_copy(&claim.dir, id, &tools, max_height, progress, &claim.cancel)
            .map_err(message)?;
        self.view_after(claim)
    }

    /// Deletes a video's playback copy, so that the video itself is shown.
    pub fn drop_playback_copy(&self, id: &str) -> Res<CaseView> {
        let claim = self.claim()?;
        drop_playback_copy(&claim.dir, id).map_err(message)?;
        self.view_after(claim)
    }

    /// Says which language is spoken in the open case, or with `None` leaves
    /// it to be worked out. Transcripts already finished stay as they are.
    pub fn set_language(&self, language: Option<String>) -> Res<CaseView> {
        self.change(|case| case.set_language(language.as_deref()))
    }

    /// Transcribes the open case in the background with the model that
    /// `load` makes, carrying on from whatever is already done. `emit` is
    /// called from that thread, last of all with how it ended.
    pub fn start_transcription(
        &self,
        load: LoadModel,
        emit: impl Fn(SpeechEvent) + Send + 'static,
    ) -> Res<()> {
        let cancel = Arc::new(AtomicBool::new(false));
        let dir = {
            let mut state = self.state();
            let dir = state.open.clone().ok_or("No case is open.")?;
            if state.speech.is_some() {
                return Err("Transcription is already running.".to_string());
            }
            state.speech = Some((dir.clone(), cancel.clone()));
            dir
        };
        let session = self.clone();
        thread::spawn(move || {
            emit(SpeechEvent::Loading);
            let outcome = load()
                .and_then(|mut model| session.transcribe(&dir, model.as_mut(), &cancel, &emit));
            session.state().speech = None;
            emit(match outcome {
                Ok(()) => match progress_of(&dir) {
                    Ok(tracks) => SpeechEvent::Finished { tracks },
                    Err(e) => SpeechEvent::Failed {
                        message: message(e),
                    },
                },
                Err(Error::Cancelled) => SpeechEvent::Stopped,
                Err(e) => SpeechEvent::Failed {
                    message: message(e),
                },
            });
        });
        Ok(())
    }

    /// Asks the running transcription to stop. What it has saved stays.
    pub fn stop_transcription(&self) {
        if let Some((_, cancel)) = &self.state().speech {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// How far the open case's transcripts have come.
    pub fn transcription(&self) -> Res<SpeechView> {
        let state = self.state();
        let dir = state.open.clone().ok_or("No case is open.")?;
        let running = matches!(&state.speech, Some((d, _)) if *d == dir);
        drop(state);
        Ok(SpeechView {
            running,
            tracks: progress_of(&dir).map_err(message)?,
        })
    }

    /// The lines of a video's transcript in the open case as the reviewer
    /// has them, as far as it has been transcribed.
    pub fn lines(&self, id: &str) -> Res<Vec<Line>> {
        let dir = self.state().open.clone().ok_or("No case is open.")?;
        review::lines_of(&dir, id).map_err(message)
    }

    /// Corrects the text of the line that begins with word `first`, or with
    /// `None` puts the machine's back.
    pub fn edit_line(&self, id: &str, first: usize, text: Option<String>) -> Res<Vec<Line>> {
        self.review(|dir| review::set_text(dir, id, first, text.as_deref()))
    }

    /// Says who spoke the lines that begin with `firsts`, or nobody.
    pub fn label_lines(
        &self,
        id: &str,
        firsts: &[usize],
        speaker: Option<String>,
    ) -> Res<Vec<Line>> {
        self.review(|dir| review::set_speaker(dir, id, firsts, speaker.as_deref()))
    }

    /// Splits a line before word `before` of what it shows.
    pub fn split_line(&self, id: &str, first: usize, before: usize) -> Res<Vec<Line>> {
        self.review(|dir| review::split(dir, id, first, before))
    }

    /// Joins a line to the one after it.
    pub fn merge_line(&self, id: &str, first: usize) -> Res<Vec<Line>> {
        self.review(|dir| review::merge(dir, id, first))
    }

    /// The work on a video's transcript that was set aside when the
    /// transcript was made again, newest first.
    pub fn set_aside(&self, id: &str) -> Res<Vec<Aside>> {
        let dir = self.state().open.clone().ok_or("No case is open.")?;
        review::asides(&dir, id).map_err(message)
    }

    /// What putting the set-aside work called `name` back would do.
    pub fn weigh_set_aside(&self, id: &str, name: &str) -> Res<Weighed> {
        let dir = self.state().open.clone().ok_or("No case is open.")?;
        review::weigh(&dir, id, name).map_err(message)
    }

    /// Puts the set-aside work called `name` back where its words still
    /// stand. Work on the transcript now is set aside in its turn.
    pub fn put_back(&self, id: &str, name: &str) -> Res<PutBack> {
        self.review(|dir| review::put_back(dir, id, name))
            .map(|(done, lines)| PutBack { done, lines })
    }

    pub fn add_speaker(&self, name: &str) -> Res<CaseView> {
        self.change(|case| case.add_speaker(name).map(|_| ()))
    }

    pub fn rename_speaker(&self, id: &str, name: &str) -> Res<CaseView> {
        self.change(|case| case.rename_speaker(id, name))
    }

    /// Takes a speaker off the list. Lines said by them lose the label.
    pub fn remove_speaker(&self, id: &str) -> Res<CaseView> {
        self.change(|case| {
            if case.remove_speaker(id) {
                Ok(())
            } else {
                Err(Error::BadCase(format!("no speaker with id {id}")))
            }
        })
    }

    /// Flags the moment `local_s` seconds into a video, with a note and, if
    /// it is flagged from a transcript line, the video whose transcript that
    /// is and the line's first word.
    pub fn add_flag(
        &self,
        source_id: &str,
        local_s: f64,
        note: &str,
        line: Option<(String, usize)>,
    ) -> Res<CaseView> {
        let claim = self.claim()?;
        let quote = match &line {
            Some((id, first)) => Some(review::quote_of(&claim.dir, id, *first).map_err(message)?),
            None => None,
        };
        let mut case = Case::open(&claim.dir).map_err(message)?;
        case.add_flag(source_id, local_s, note, quote)
            .map_err(message)?;
        case.save(&claim.dir).map_err(message)?;
        self.view_after(claim)
    }

    pub fn set_flag_note(&self, id: &str, note: &str) -> Res<CaseView> {
        self.change(|case| case.set_flag_note(id, note))
    }

    pub fn remove_flag(&self, id: &str) -> Res<CaseView> {
        self.change(|case| {
            if case.remove_flag(id) {
                Ok(())
            } else {
                Err(Error::BadCase(format!("no flag with id {id}")))
            }
        })
    }

    /// What the quote of each flag that has one says now, by flag id: a line
    /// corrected after it was flagged is quoted as corrected.
    pub fn quotes(&self) -> Res<BTreeMap<String, QuoteView>> {
        let dir = self.state().open.clone().ok_or("No case is open.")?;
        let case = Case::open(&dir).map_err(message)?;
        let (ids, quotes): (Vec<_>, Vec<_>) = case
            .flags
            .iter()
            .filter_map(|f| f.quote.as_ref().map(|q| (f.id.clone(), q)))
            .unzip();
        let now = review::quoted(&dir, &quotes).map_err(message)?;
        Ok(ids
            .into_iter()
            .zip(now)
            .map(|(id, (text, corrected))| (id, QuoteView { text, corrected }))
            .collect())
    }

    /// Writes a transcript or the list of flags of the open case to the
    /// file `to`. `app` is this app's name and version, which the file says
    /// it was made with. The case is not changed.
    pub fn export(&self, what: &What, format: Format, to: &Path, app: &str) -> Res<()> {
        let dir = self.state().open.clone().ok_or("No case is open.")?;
        export(&dir, what, format, to, &Stamp::now(app)).map_err(message)
    }

    /// Makes one change to the reviewer's transcript of the open case.
    fn review<T>(&self, f: impl FnOnce(&Path) -> plainview_core::Result<T>) -> Res<T> {
        // Transcription holds the case only while it saves a piece, which is
        // soon over; an import does not let go, and the reviewer is told.
        let mut tries = 0;
        let claim = loop {
            match self.claim() {
                Ok(claim) => break claim,
                Err(_) if tries < REVIEW_TRIES && self.state().speech.is_some() => {
                    tries += 1;
                    thread::sleep(REVIEW_WAIT);
                }
                Err(e) => return Err(e),
            }
        };
        f(&claim.dir).map_err(message)
    }

    /// Deletes a video's machine transcript, so that it is made afresh. What
    /// the reviewer did to it is set aside.
    pub fn drop_transcript(&self, id: &str) -> Res<SpeechView> {
        let claim = self.claim()?;
        forget_transcript(&claim.dir, id).map_err(message)?;
        drop(claim);
        self.transcription()
    }

    /// One piece after another until every track is done.
    fn transcribe(
        &self,
        dir: &Path,
        model: &mut dyn Transcriber,
        cancel: &AtomicBool,
        emit: &dyn Fn(SpeechEvent),
    ) -> plainview_core::Result<()> {
        let name = model.model().to_string();
        let stopped =
            || cancel.load(Ordering::Relaxed) || self.state().open.as_deref() != Some(dir);
        loop {
            if stopped() {
                return Err(Error::Cancelled);
            }
            // A case being lined up again has no tracks to go by for now.
            if Case::open(dir)?.sync.is_none() {
                thread::sleep(SPEECH_WAIT);
                continue;
            }
            let Some(job) = next_job(dir, &name)? else {
                return Ok(());
            };
            let heard = hear(dir, &job, model, cancel)?;
            // Saved under the claim, so that it cannot cross a change to the
            // case; if something else holds it, this waits its turn.
            let claim = loop {
                if stopped() {
                    return Err(Error::Cancelled);
                }
                match self.claim() {
                    Ok(claim) if claim.dir == dir => break claim,
                    _ => thread::sleep(SPEECH_WAIT),
                }
            };
            let kept = keep(dir, &job, heard, &name);
            drop(claim);
            if kept? {
                emit(SpeechEvent::Progress {
                    source_id: job.source_id,
                    tracks: progress_of(dir)?,
                });
            }
        }
    }

    /// The speech models and whether each is on this computer.
    pub fn models(&self) -> Vec<ModelView> {
        models::list(self.store.dir())
    }

    /// Where the model `id` is kept, if it is on this computer.
    pub fn model_path(&self, id: &str) -> Res<PathBuf> {
        let model = Model::find(id).ok_or("There is no such model.")?;
        let path = model.path(self.store.dir());
        if !path.is_file() {
            return Err("That model has not been downloaded.".to_string());
        }
        Ok(path)
    }

    /// Fetches the model `id`, calling `progress` with the bytes had so far.
    /// One download runs at a time; [`Session::cancel_download`] stops it.
    pub fn download_model(&self, id: &str, progress: &mut dyn FnMut(u64)) -> Res<Vec<ModelView>> {
        let model = Model::find(id).ok_or("There is no such model.")?;
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut state = self.state();
            if state.download.is_some() {
                return Err("A model is already being downloaded.".to_string());
            }
            state.download = Some((model.id, cancel.clone()));
        }
        let outcome = models::download(model, self.store.dir(), progress, &cancel);
        self.state().download = None;
        outcome?;
        Ok(self.models())
    }

    pub fn cancel_download(&self) {
        if let Some((_, cancel)) = &self.state().download {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Remembers which model to transcribe with.
    pub fn set_model(&self, id: Option<String>) -> Res<Settings> {
        if let Some(id) = &id {
            Model::find(id).ok_or("There is no such model.")?;
        }
        let settings = Settings {
            model: id,
            ..self.store.settings()
        };
        self.store
            .save_settings(&settings)
            .map_err(|e| e.to_string())?;
        Ok(settings)
    }

    /// The clips of the playback self-test, generated on first use and kept
    /// with the app's own files.
    pub fn self_test_set(&self) -> Res<SelfTestSet> {
        let tools = self.tools()?;
        let encoder = pick_encoder(&tools).map_err(message)?;
        let folder = self.store.dir().join("self-test");
        let mut clips = Vec::new();
        for (i, (width, height, start_s)) in SELF_TEST_CLIPS.into_iter().enumerate() {
            let id = format!("camera-{}", i + 1);
            let path = folder.join(format!("{id}-{}.{}", encoder.name, encoder.format));
            if !path.is_file() {
                let clip = TestClip {
                    width,
                    height,
                    seconds: SELF_TEST_CLIP_S,
                    start_s,
                };
                make_test_clip(&tools, encoder, clip, &path).map_err(message)?;
            }
            clips.push(SelfTestClip {
                id,
                path,
                width,
                height,
                offset_s: start_s,
                duration_s: SELF_TEST_CLIP_S,
            });
        }
        Ok(SelfTestSet {
            encoder: encoder.name.to_string(),
            clips,
        })
    }

    pub fn settings(&self) -> Settings {
        self.store.settings()
    }

    /// Sets the folder searched for ffmpeg and ffprobe before `PATH`. It is
    /// kept only if both can then be found.
    pub fn set_ffmpeg_dir(&self, dir: Option<PathBuf>) -> Res<Settings> {
        Tools::locate(dir.as_deref()).map_err(tools_message)?;
        let settings = Settings {
            ffmpeg_dir: dir,
            ..self.store.settings()
        };
        self.store
            .save_settings(&settings)
            .map_err(|e| e.to_string())?;
        Ok(settings)
    }

    /// Keeps the user's answer to whether the app may ask about new versions.
    pub fn set_check_updates(&self, allowed: bool) -> Res<Settings> {
        let settings = Settings {
            check_updates: Some(allowed),
            ..self.store.settings()
        };
        self.store
            .save_settings(&settings)
            .map_err(|e| e.to_string())?;
        Ok(settings)
    }

    /// A released version newer than `current`, if the user has said the app
    /// may ask and there is one. Without that yes, nothing is asked.
    pub fn check_update(
        &self,
        repository: &str,
        current: &str,
        agent: &str,
    ) -> Res<Option<Update>> {
        if self.store.settings().check_updates != Some(true) {
            return Ok(None);
        }
        update::check(repository, current, agent)
    }

    /// [`Session::check_update`], asking at any address and as any kind of
    /// computer.
    pub fn check_update_at(
        &self,
        api: &str,
        current: &str,
        agent: &str,
        releases: &str,
        computer: Option<Computer>,
    ) -> Res<Option<Update>> {
        if self.store.settings().check_updates != Some(true) {
            return Ok(None);
        }
        update::check_at(api, current, agent, releases, computer)
    }

    /// The ffmpeg and ffprobe that would be used now.
    pub fn tools(&self) -> Res<Tools> {
        let dirs: Vec<PathBuf> = [self.store.settings().ffmpeg_dir, self.bundled_tools.clone()]
            .into_iter()
            .flatten()
            .collect();
        Tools::locate_in(&dirs).map_err(tools_message)
    }

    /// Changes the open case and saves it.
    fn change(&self, f: impl FnOnce(&mut Case) -> plainview_core::Result<()>) -> Res<CaseView> {
        let claim = self.claim()?;
        let mut case = Case::open(&claim.dir).map_err(message)?;
        f(&mut case).map_err(message)?;
        case.save(&claim.dir).map_err(message)?;
        self.view_after(claim)
    }

    /// Takes the sole right to change the open case, or says that something
    /// else is changing it.
    fn claim(&self) -> Res<Claim> {
        let mut state = self.state();
        let dir = state.open.clone().ok_or("No case is open.")?;
        if state.import.is_some() {
            return Err(BUSY.to_string());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        state.import = Some((dir.clone(), cancel.clone()));
        Ok(Claim {
            state: self.state.clone(),
            dir,
            cancel,
        })
    }

    /// The case as it stands once the work under `claim` is over.
    fn view_after(&self, claim: Claim) -> Res<CaseView> {
        let dir = claim.dir.clone();
        drop(claim);
        self.view_of(&dir)
    }

    fn view_of(&self, dir: &Path) -> Res<CaseView> {
        let case = Case::open(dir).map_err(message)?;
        let importing = matches!(&self.state().import, Some((d, _)) if d == dir);
        let mut files = BTreeMap::new();
        let mut audio_missing = false;
        for source in &case.sources {
            let copy = case
                .playback_copies
                .get(&source.id)
                .map(|c| Case::playback_path(dir, &c.file_name))
                .filter(|path| path.is_file());
            audio_missing |= source.has_audio && !Case::audio_path(dir, &source.id).is_file();
            files.insert(
                source.id.clone(),
                FileView {
                    present: source.path.is_file(),
                    uses_copy: copy.is_some(),
                    play_path: copy.unwrap_or_else(|| source.path.clone()),
                },
            );
        }
        let needs_import = !case.sources.is_empty() && (case.sync.is_none() || audio_missing);
        Ok(CaseView {
            dir: dir.to_path_buf(),
            case,
            files,
            importing,
            needs_import,
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // The state is a few plain values, sound even if a holder panicked.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// `name` as a folder name every system accepts.
fn folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    // Windows drops trailing dots, and a leading one hides the folder.
    words.join(" ").trim_matches('.').trim().to_string()
}

fn stage_name(stage: Stage) -> &'static str {
    match stage {
        Stage::Fingerprint => "fingerprint",
        Stage::Decode => "decode",
        Stage::Sync => "sync",
    }
}

fn message(e: Error) -> String {
    e.to_string()
}

fn tools_message(e: Error) -> String {
    format!("{e}. Install ffmpeg, or choose the folder that holds ffmpeg and ffprobe in Settings.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_are_safe_everywhere() {
        assert_eq!(folder_name("  March  stop "), "March stop");
        assert_eq!(folder_name("a/b\\c:d*e?f\"g<h>i|j"), "a b c d e f g h i j");
        assert_eq!(folder_name("..hidden.."), "hidden");
        assert_eq!(folder_name("tab\there"), "tab here");
        assert_eq!(folder_name(" /. "), "");
        assert_eq!(folder_name("Señal 3"), "Señal 3");
    }

    #[test]
    fn nothing_else_changes_a_case_while_it_is_claimed() {
        let root = tempfile::tempdir().unwrap();
        let session = Session::new(Store::new(root.path().join("app data")));
        session.create(&root.path().join("case"), "Test").unwrap();

        let claim = session.claim().unwrap();
        assert_eq!(session.claim().err().as_deref(), Some(BUSY));
        assert_eq!(session.set_wall_clock(None).err().as_deref(), Some(BUSY));
        assert_eq!(session.remove_video("a").err().as_deref(), Some(BUSY));
        assert_eq!(session.drop_playback_copy("a").err().as_deref(), Some(BUSY));
        assert_eq!(
            session.start_import(vec![], |_| {}).err().as_deref(),
            Some(BUSY)
        );

        drop(claim);
        session.set_wall_clock(None).unwrap();
        // A change that fails lets go of the case too.
        assert!(session.remove_video("a").is_err());
        session.set_wall_clock(None).unwrap();
    }
}
