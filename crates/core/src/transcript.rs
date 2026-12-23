//! Machine transcripts: what was said on each audio track, word by word.
//!
//! A track is transcribed a piece at a time, each piece cut at a quiet moment
//! and saved as soon as it is done, so that stopped work carries on from the
//! last finished piece. The speech model itself is behind [`Transcriber`].

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::case::{create_fresh, io_error, is_valid_id, now_rfc3339, remove_if_present, Case};
use crate::envelope::frame_rms;
use crate::{wav, Error, Result, HOP, SR};

const SCHEMA_VERSION: u32 = 1;
/// How long a piece is meant to be, in seconds.
const PIECE_S: usize = 300;
/// A piece may end this much before or after that, at the quietest moment.
const SEARCH_S: usize = 30;
/// The quiet looked for lasts this many envelope hops (half a second).
const QUIET_HOPS: usize = 50;
/// The language is judged from this many stretches of the recording, each
/// this long: the model looks at half a minute at a time.
const LANGUAGE_WINDOWS: usize = 5;
const LANGUAGE_WINDOW_S: usize = 30;

/// Languages written without spaces between words.
const UNSPACED: [&str; 6] = ["zh", "ja", "th", "lo", "my", "yue"];

/// Whether words in the language with this code are written apart.
pub fn written_with_spaces(language: &str) -> bool {
    !UNSPACED.contains(&language)
}

/// One word and when it was said, in seconds into the source's own file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start_s: f64,
    pub end_s: f64,
    /// How sure the model was of this word, from 0 to 1.
    pub p: f32,
}

/// A stretch of speech, as the model divided it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start_s: f64,
    pub end_s: f64,
    pub text: String,
    /// The mean of its words' `p`.
    pub confidence: f32,
    pub words: Vec<Word>,
}

/// The contents of `transcripts/machine/<source id>.json`. This is the
/// model's own output and is never edited by hand.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub schema_version: u32,
    pub source_id: String,
    /// Fingerprint of the source whose audio this is.
    pub sha256: String,
    /// The model that made it.
    pub model: String,
    /// The language spoken, as a short code such as `en`.
    pub language: String,
    /// RFC 3339 UTC, when the last piece was added.
    pub made: String,
    /// Samples of the audio, at [`SR`], that have been transcribed.
    pub done_samples: u64,
    pub complete: bool,
    pub segments: Vec<Segment>,
}

/// What a model heard in one piece of audio. Times are seconds from the
/// start of the piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub language: String,
    pub segments: Vec<Segment>,
}

/// Something that turns speech into words.
pub trait Transcriber {
    /// A name for the model, recorded with what it makes.
    fn model(&self) -> &str;

    /// How likely each language is to be the one spoken in `samples`, mono at
    /// [`SR`] and about half a minute long, by code. Languages it thinks
    /// unlikely may be left out.
    fn languages(&mut self, samples: &[i16]) -> Result<Vec<(String, f32)>>;

    /// Transcribes `samples`, mono at [`SR`]. With no `language` it works out
    /// which is spoken from the start of them. It should give up with [`Error::Cancelled`] soon after
    /// `cancel` is set.
    fn hear(
        &mut self,
        samples: &[i16],
        language: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<Heard>;
}

/// The next piece of audio to transcribe.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub source_id: String,
    pub sha256: String,
    /// First sample of the piece and how many there are.
    pub start: usize,
    pub len: usize,
    /// Samples in the whole recording.
    pub total: usize,
    /// The language to transcribe in; `None` to have it worked out.
    pub language: Option<String>,
}

/// How far one track's transcript has come.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TrackProgress {
    /// The source whose audio is transcribed for this track.
    pub source_id: String,
    pub done_s: f64,
    pub total_s: f64,
    pub complete: bool,
}

impl Transcript {
    pub fn path(dir: &Path, source_id: &str) -> PathBuf {
        folder(dir).join(format!("{source_id}.json"))
    }

    /// The transcript of a source in the case in `dir`, if one was started.
    pub fn open(dir: &Path, source_id: &str) -> Result<Option<Transcript>> {
        if !is_valid_id(source_id) {
            return Err(Error::BadCase(format!("invalid source id {source_id:?}")));
        }
        let path = Self::path(dir, source_id);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_error(&path, e)),
        };
        let bad = |detail: String| Error::BadCase(format!("{}: {detail}", path.display()));
        let json: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| bad(e.to_string()))?;
        match json.get("schema_version").and_then(|v| v.as_u64()) {
            Some(v) if v == u64::from(SCHEMA_VERSION) => {}
            Some(v) => return Err(bad(format!("unsupported schema version {v}"))),
            None => return Err(bad("no schema version".to_string())),
        }
        let transcript: Transcript =
            serde_json::from_value(json).map_err(|e| bad(e.to_string()))?;
        if transcript.source_id != source_id {
            return Err(bad(format!("is for source {:?}", transcript.source_id)));
        }
        Ok(Some(transcript))
    }

    /// Writes the transcript in `dir`, replacing the old one in one step.
    pub fn save(&self, dir: &Path) -> Result<()> {
        let folder = folder(dir);
        fs::create_dir_all(&folder).map_err(|e| io_error(&folder, e))?;
        let path = Self::path(dir, &self.source_id);
        let tmp = folder.join(format!("{}.json.tmp", self.source_id));
        let bad = |e: serde_json::Error| Error::BadCase(format!("{}: {e}", path.display()));
        let mut json = serde_json::to_vec_pretty(self).map_err(bad)?;
        json.push(b'\n');
        serde_json::from_slice::<Transcript>(&json).map_err(bad)?;

        let mut file = create_fresh(&tmp)?;
        file.write_all(&json)
            .and_then(|()| file.sync_all())
            .map_err(|e| io_error(&tmp, e))?;
        // Windows cannot rename a file that is still open.
        drop(file);
        fs::rename(&tmp, &path).map_err(|e| io_error(&path, e))
    }

    /// Deletes a source's transcript in `dir`, finished or not.
    pub fn remove(dir: &Path, source_id: &str) -> Result<()> {
        remove_if_present(&folder(dir).join(format!("{source_id}.json.tmp")))?;
        remove_if_present(&Self::path(dir, source_id))
    }
}

fn folder(dir: &Path) -> PathBuf {
    dir.join("transcripts").join("machine")
}

/// The source to transcribe for each track that has audio: the one of the
/// track's sources whose transcript the reviewer has worked on, else one
/// that has a transcript at all, else the track's lead.
pub(crate) fn tracked(case: &Case, dir: &Path) -> Result<Vec<(String, Option<Transcript>)>> {
    let Some(sync) = &case.sync else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for track in &sync.tracks {
        let audible = |id: &str| case.sources.iter().any(|s| s.id == id && s.has_audio);
        if !audible(&track.id) {
            continue;
        }
        // The lead first, then the others.
        let mut ids = vec![&track.id];
        ids.extend(track.source_ids.iter().filter(|id| **id != track.id));
        let mut chosen = (track.id.clone(), None);
        for id in ids {
            let Some(found) = Transcript::open(dir, id)? else {
                continue;
            };
            // One the reviewer has worked on is kept over any other.
            let reviewed = crate::review::has_work(dir, id);
            if chosen.1.is_none() || reviewed {
                chosen = (id.clone(), Some(found));
            }
            if reviewed {
                break;
            }
        }
        out.push(chosen);
    }
    Ok(out)
}

/// The next piece of the case in `case_dir` to transcribe with the model
/// named `model`, or `None` when every track is done or the case is not
/// synced. Nothing is written.
///
/// A transcript that was left unfinished is carried on, unless it was begun
/// with another model, in another language than the case now asks for, or
/// from audio that has since changed; then it is begun again. A finished one
/// is redone only if its audio has changed.
pub fn next_job(case_dir: &Path, model: &str) -> Result<Option<Job>> {
    let case = Case::open(case_dir)?;
    for (id, transcript) in tracked(&case, case_dir)? {
        let Some(source) = case.sources.iter().find(|s| s.id == id) else {
            continue;
        };
        let wav_path = Case::audio_path(case_dir, &id);
        let total = wav::sample_count(&wav_path)?;
        let usable = transcript.filter(|t| {
            t.sha256 == source.sha256
                && (t.complete
                    || (t.model == model
                        && case.language.as_ref().is_none_or(|l| *l == t.language)))
        });
        if usable.as_ref().is_some_and(|t| t.complete) {
            continue;
        }
        let start = usable.as_ref().map_or(0, |t| t.done_samples as usize);
        let language = case.language.clone().or(usable.map(|t| t.language));
        let end = next_cut(&wav_path, start, total)?;
        return Ok(Some(Job {
            source_id: id,
            sha256: source.sha256.clone(),
            start,
            len: end - start,
            total,
            language,
        }));
    }
    Ok(None)
}

/// Runs the model over the audio of `job`. This is the long part; it writes
/// nothing.
pub fn hear(
    case_dir: &Path,
    job: &Job,
    transcriber: &mut dyn Transcriber,
    cancel: &AtomicBool,
) -> Result<Heard> {
    let path = Case::audio_path(case_dir, &job.source_id);
    let language = match &job.language {
        Some(language) => language.clone(),
        None => spoken_language(&path, job.total, transcriber, cancel)?,
    };
    let samples = wav::read_range(&path, job.start, job.len)?;
    transcriber.hear(&samples, Some(&language), cancel)
}

/// Adds what was heard for `job` to its transcript and saves it. Answers
/// false, writing nothing, if the case has changed so that the piece no
/// longer belongs: the source has gone or changed, or the transcript is not
/// where the job left it.
pub fn keep(case_dir: &Path, job: &Job, heard: Heard, model: &str) -> Result<bool> {
    let case = Case::open(case_dir)?;
    let wanted = case
        .sources
        .iter()
        .any(|s| s.id == job.source_id && s.sha256 == job.sha256);
    if !wanted {
        return Ok(false);
    }
    let mut transcript = if job.start == 0 {
        // Begun afresh: what the reviewer did was about the old words.
        crate::review::set_aside(case_dir, &job.source_id)?;
        Transcript {
            schema_version: SCHEMA_VERSION,
            source_id: job.source_id.clone(),
            sha256: job.sha256.clone(),
            model: model.to_string(),
            language: heard.language.clone(),
            made: String::new(),
            done_samples: 0,
            complete: false,
            segments: Vec::new(),
        }
    } else {
        match Transcript::open(case_dir, &job.source_id)? {
            Some(t)
                if t.done_samples as usize == job.start
                    && t.sha256 == job.sha256
                    && t.model == model =>
            {
                t
            }
            _ => return Ok(false),
        }
    };

    let from_s = job.start as f64 / f64::from(SR);
    let to_s = (job.start + job.len) as f64 / f64::from(SR);
    let place = |s: f64| (from_s + s).clamp(from_s, to_s);
    for mut segment in heard.segments {
        segment.start_s = place(segment.start_s);
        segment.end_s = place(segment.end_s);
        for word in &mut segment.words {
            word.start_s = place(word.start_s);
            word.end_s = place(word.end_s);
        }
        transcript.segments.push(segment);
    }
    transcript.done_samples = (job.start + job.len) as u64;
    transcript.complete = job.start + job.len >= job.total;
    transcript.made = now_rfc3339();
    transcript.save(case_dir)?;
    Ok(true)
}

/// Transcribes every track of the case in `case_dir` that is not yet done,
/// calling `progress` after each piece. Given up with [`Error::Cancelled`]
/// once `cancel` is set; what was finished stays, and a later call carries on.
pub fn transcribe_until(
    case_dir: &Path,
    transcriber: &mut dyn Transcriber,
    progress: &mut dyn FnMut(&[TrackProgress]),
    cancel: &AtomicBool,
) -> Result<()> {
    let model = transcriber.model().to_string();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let Some(job) = next_job(case_dir, &model)? else {
            return Ok(());
        };
        let heard = hear(case_dir, &job, transcriber, cancel)?;
        keep(case_dir, &job, heard, &model)?;
        progress(&progress_of(case_dir)?);
    }
}

/// How far the transcript of each track with audio has come.
pub fn progress_of(case_dir: &Path) -> Result<Vec<TrackProgress>> {
    let case = Case::open(case_dir)?;
    let mut out = Vec::new();
    for (id, transcript) in tracked(&case, case_dir)? {
        let source = case.sources.iter().find(|s| s.id == id);
        let current = transcript.filter(|t| source.is_some_and(|s| s.sha256 == t.sha256));
        let total = wav::sample_count(&Case::audio_path(case_dir, &id))?;
        out.push(TrackProgress {
            source_id: id,
            done_s: current.as_ref().map_or(0, |t| t.done_samples) as f64 / f64::from(SR),
            total_s: total as f64 / f64::from(SR),
            complete: current.is_some_and(|t| t.complete),
        });
    }
    Ok(out)
}

/// The language spoken in a whole recording. A recording often opens with
/// silence or noise, from which a model will name any language at all, so
/// the loudest stretches from all through it are each judged and the
/// language they most agree on is taken.
fn spoken_language(
    wav_path: &Path,
    total: usize,
    transcriber: &mut dyn Transcriber,
    cancel: &AtomicBool,
) -> Result<String> {
    let sr = SR as usize;
    // One level a second, read a minute at a time.
    let mut levels: Vec<f32> = Vec::with_capacity(total / sr + 1);
    for start in (0..total).step_by(60 * sr) {
        levels.extend(frame_rms(&wav::read_range(wav_path, start, 60 * sr)?, sr));
    }
    let mut votes: Vec<(String, f32)> = Vec::new();
    for second in loudest_windows(&levels, LANGUAGE_WINDOW_S, LANGUAGE_WINDOWS) {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let window = wav::read_range(wav_path, second * sr, LANGUAGE_WINDOW_S * sr)?;
        for (language, p) in transcriber.languages(&window)? {
            match votes.iter_mut().find(|(l, _)| *l == language) {
                Some(vote) => vote.1 += p,
                None => votes.push((language, p)),
            }
        }
    }
    votes
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(language, _)| language)
        .ok_or_else(|| Error::BadCase("the speech model named no language".to_string()))
}

/// Where up to `count` stretches of `len` values with the highest sums
/// start, none overlapping another, the highest first. A recording shorter
/// than `len` is one stretch.
pub fn loudest_windows(levels: &[f32], len: usize, count: usize) -> Vec<usize> {
    if levels.len() <= len {
        return vec![0];
    }
    let mut sums: Vec<(f64, usize)> = Vec::with_capacity(levels.len() - len + 1);
    let mut sum: f64 = levels[..len].iter().map(|&v| f64::from(v)).sum();
    sums.push((sum, 0));
    for start in 1..=levels.len() - len {
        sum += f64::from(levels[start + len - 1]) - f64::from(levels[start - 1]);
        sums.push((sum, start));
    }
    // Loudest first; of equals, the earliest.
    sums.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut chosen: Vec<usize> = Vec::new();
    for (_, start) in sums {
        if chosen.len() == count {
            break;
        }
        if chosen.iter().all(|&c| start.abs_diff(c) >= len) {
            chosen.push(start);
        }
    }
    chosen
}

/// Where the piece that starts at sample `start` should end: at the quietest
/// moment near [`PIECE_S`] on, or at the end if little more than that is left.
fn next_cut(wav_path: &Path, start: usize, total: usize) -> Result<usize> {
    let sr = SR as usize;
    if total.saturating_sub(start) <= (PIECE_S + SEARCH_S) * sr {
        return Ok(total);
    }
    let from = start + (PIECE_S - SEARCH_S) * sr;
    let window = wav::read_range(wav_path, from, 2 * SEARCH_S * sr)?;
    Ok(from + quietest(&frame_rms(&window, HOP), QUIET_HOPS) * HOP)
}

/// The middle of the quietest run of `run` values in `level`, as an index;
/// the first such run if several are as quiet.
pub fn quietest(level: &[f32], run: usize) -> usize {
    if level.len() <= run || run == 0 {
        return level.len() / 2;
    }
    let mut sum: f64 = level[..run].iter().map(|&v| f64::from(v)).sum();
    let (mut best, mut best_at) = (sum, 0);
    for i in run..level.len() {
        sum += f64::from(level[i]) - f64::from(level[i - run]);
        if sum < best - 1e-9 {
            (best, best_at) = (sum, i + 1 - run);
        }
    }
    best_at + run / 2
}
