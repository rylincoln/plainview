//! The reviewer's version of a transcript: corrections, speaker labels, and
//! lines split or joined, kept apart from the machine's words and on top of
//! them.
//!
//! Only the lines the reviewer has touched are stored. Each says which of the
//! machine's words it is made of, so that it can always be traced back and
//! put back. Everything else shows as the machine divided it, which is how
//! lines keep appearing while a recording is still being transcribed.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::case::{
    create_fresh, io_error, is_valid_id, now_rfc3339, remove_if_present, Case, Quote, Speaker,
};
use crate::transcript::{written_with_spaces, Transcript, Word};
use crate::{Error, Result};

const SCHEMA_VERSION: u32 = 1;
/// Set-aside work goes back on words that begin within this many seconds of
/// where they began before: a model made again times a word a little
/// differently, but does not move it.
const SAME_MOMENT_S: f64 = 3.0;
/// A line the model was less sure of than this is marked until corrected.
pub const LOW_CONFIDENCE: f32 = 0.6;

/// A line the reviewer has corrected, labelled, split off or joined up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// The machine's words it is made of: the first, and one past the last,
    /// counting every word of the transcript from 0.
    pub first: usize,
    pub end: usize,
    /// The reviewer's text; absent while the machine's stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// A speaker's id from `case.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    /// The machine's words the line is made of, as they read when it was
    /// saved. They are what lets work that was set aside be put back on a
    /// transcript made again: a line goes back only where these words still
    /// stand. Absent in files written before this was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heard: Option<String>,
    /// When the first of those words begins, in seconds into the source's
    /// own file. The same words said at another time are another line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heard_s: Option<f64>,
}

impl Kept {
    /// Whether the line has a correction or a speaker, not only a shape.
    fn is_work(&self) -> bool {
        self.text.is_some() || self.speaker.is_some()
    }
}

/// The contents of `transcripts/reviewed/<source id>.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reviewed {
    pub schema_version: u32,
    pub source_id: String,
    /// The machine transcript this was made on top of: the fingerprint of
    /// its audio's source, its model and its language.
    pub sha256: String,
    pub model: String,
    pub language: String,
    /// In order, none overlapping another.
    pub lines: Vec<Kept>,
}

/// A line of a transcript as the reviewer has it, for showing.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    /// The machine's words it is made of, as in [`Kept`]. `first` names the
    /// line when it is to be changed.
    pub first: usize,
    pub end: usize,
    /// Seconds into the source's own file.
    pub start_s: f64,
    pub end_s: f64,
    /// What to show.
    pub text: String,
    /// The words of `text`: where the line can be split.
    pub words: Vec<String>,
    /// What the machine heard for these words.
    pub machine_text: String,
    /// Whether `text` is the reviewer's.
    pub edited: bool,
    /// The id of a speaker who is in the case.
    pub speaker: Option<String>,
    /// Whether the model was unsure of it and nobody has corrected it.
    pub low: bool,
}

impl Reviewed {
    pub fn path(dir: &Path, source_id: &str) -> PathBuf {
        folder(dir).join(format!("{source_id}.json"))
    }

    /// The reviewer's work on a source in the case in `dir`, if there is any.
    pub fn open(dir: &Path, source_id: &str) -> Result<Option<Reviewed>> {
        if !is_valid_id(source_id) {
            return Err(Error::BadCase(format!("invalid source id {source_id:?}")));
        }
        Self::read(&Self::path(dir, source_id), source_id)
    }

    /// The reviewer's work on `source_id` in the file at `path`, if there is
    /// such a file.
    fn read(path: &Path, source_id: &str) -> Result<Option<Reviewed>> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_error(path, e)),
        };
        let bad = |detail: String| Error::BadCase(format!("{}: {detail}", path.display()));
        let json: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| bad(e.to_string()))?;
        match json.get("schema_version").and_then(|v| v.as_u64()) {
            Some(v) if v == u64::from(SCHEMA_VERSION) => {}
            Some(v) => return Err(bad(format!("unsupported schema version {v}"))),
            None => return Err(bad("no schema version".to_string())),
        }
        let reviewed: Reviewed = serde_json::from_value(json).map_err(|e| bad(e.to_string()))?;
        if reviewed.source_id != source_id {
            return Err(bad(format!("is for source {:?}", reviewed.source_id)));
        }
        Ok(Some(reviewed))
    }

    /// Writes it in `dir`, replacing the old one in one step.
    pub fn save(&self, dir: &Path) -> Result<()> {
        let folder = folder(dir);
        fs::create_dir_all(&folder).map_err(|e| io_error(&folder, e))?;
        let path = Self::path(dir, &self.source_id);
        let tmp = folder.join(format!("{}.json.tmp", self.source_id));
        let bad = |e: serde_json::Error| Error::BadCase(format!("{}: {e}", path.display()));
        let mut json = serde_json::to_vec_pretty(self).map_err(bad)?;
        json.push(b'\n');

        let mut file = create_fresh(&tmp)?;
        file.write_all(&json)
            .and_then(|()| file.sync_all())
            .map_err(|e| io_error(&tmp, e))?;
        // Windows cannot rename a file that is still open.
        drop(file);
        fs::rename(&tmp, &path).map_err(|e| io_error(&path, e))
    }

    /// Whether this was made on top of `machine` as it now is.
    fn is_on(&self, machine: &Transcript) -> bool {
        self.sha256 == machine.sha256
            && self.model == machine.model
            && self.language == machine.language
    }
}

fn folder(dir: &Path) -> PathBuf {
    dir.join("transcripts").join("reviewed")
}

/// Whether the reviewer has worked on this source's transcript.
pub fn has_work(dir: &Path, source_id: &str) -> bool {
    Reviewed::path(dir, source_id).is_file()
}

/// Puts the reviewer's work on a source out of use without deleting it: the
/// file is renamed to `<id>.<time>.set-aside.json`. Nothing happens if there
/// is none.
pub fn set_aside(dir: &Path, source_id: &str) -> Result<()> {
    set_aside_to(dir, source_id).map(|_| ())
}

/// [`set_aside`], answering the file the work is now in.
fn set_aside_to(dir: &Path, source_id: &str) -> Result<Option<PathBuf>> {
    let path = Reviewed::path(dir, source_id);
    if !path.is_file() {
        return Ok(None);
    }
    // No colons: Windows does not allow them in a file name.
    let stamp: String = now_rfc3339()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let mut to = folder(dir).join(format!("{source_id}.{stamp}{ASIDE}"));
    let mut n = 2;
    while to.exists() {
        to = folder(dir).join(format!("{source_id}.{stamp}-{n}{ASIDE}"));
        n += 1;
    }
    fs::rename(&path, &to).map_err(|e| io_error(&path, e))?;
    Ok(Some(to))
}

const ASIDE: &str = ".set-aside.json";
const PUT_BACK: &str = ".put-back.json";

/// Reviewer's work that was set aside, as a list of it shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Aside {
    /// The file's name, which is what names it to [`weigh`] and [`put_back`].
    pub name: String,
    /// When it was set aside, such as `2026-01-02T03:04:05Z`.
    pub when: String,
    /// How many of its lines have a correction or a speaker; the others
    /// were only split or joined.
    pub lines: usize,
}

/// A line of set-aside work that cannot be put back, for the reviewer to do
/// again by hand.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Left {
    /// The reviewer's text, if the line had any.
    pub text: Option<String>,
    /// A speaker's id, if the line had one.
    pub speaker: Option<String>,
    /// What the machine had heard there, where the file says.
    pub heard: Option<String>,
}

/// What putting a file of set-aside work back would do.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Weighed {
    /// How many corrected or labelled lines go back.
    pub fits: usize,
    /// How many of those are put back by their place alone, because the file
    /// was written before the machine's words were kept with each line.
    pub unchecked: usize,
    /// How many lines that were only split or joined go back.
    pub shaped: usize,
    /// The corrected or labelled lines that do not go back.
    pub left: Vec<Left>,
    /// Whether there is work on the transcript now, which would be set aside
    /// in its turn.
    pub replaces: bool,
}

/// The stamp in the name of a file of set-aside work on `source_id`.
fn stamp_of<'a>(source_id: &str, name: &'a str) -> Option<&'a str> {
    let stamp = name
        .strip_prefix(source_id)?
        .strip_prefix('.')?
        .strip_suffix(ASIDE)?;
    let plain = !stamp.is_empty() && stamp.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    plain.then_some(stamp)
}

/// `20260102T030405Z`, as [`set_aside`] writes the time, as a time again.
fn when(stamp: &str) -> String {
    let b = stamp.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    if b.len() >= 16 && digits(0..8) && b[8] == b'T' && digits(9..15) && b[15] == b'Z' {
        format!(
            "{}-{}-{}T{}:{}:{}Z",
            &stamp[0..4],
            &stamp[4..6],
            &stamp[6..8],
            &stamp[9..11],
            &stamp[11..13],
            &stamp[13..15]
        )
    } else {
        stamp.to_string()
    }
}

/// The set-aside work on a source in the case in `dir`, newest first. A file
/// that cannot be read is left out.
pub fn asides(dir: &Path, source_id: &str) -> Result<Vec<Aside>> {
    if !is_valid_id(source_id) {
        return Err(Error::BadCase(format!("invalid source id {source_id:?}")));
    }
    let folder = folder(dir);
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_error(&folder, e)),
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| io_error(&folder, e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stamp) = stamp_of(source_id, &name) else {
            continue;
        };
        if let Ok(Some(reviewed)) = Reviewed::read(&entry.path(), source_id) {
            out.push(Aside {
                when: when(stamp),
                lines: reviewed.lines.iter().filter(|l| l.is_work()).count(),
                name,
            });
        }
    }
    out.sort_by(|a, b| b.name.cmp(&a.name));
    Ok(out)
}

/// The file of set-aside work on a source that is called `name`.
fn aside(dir: &Path, source_id: &str, name: &str) -> Result<(PathBuf, Reviewed)> {
    let missing = || Error::BadCase(format!("no set-aside work called {name:?}"));
    if !is_valid_id(source_id) || stamp_of(source_id, name).is_none() {
        return Err(missing());
    }
    let path = folder(dir).join(name);
    let reviewed = Reviewed::read(&path, source_id)?.ok_or_else(missing)?;
    Ok((path, reviewed))
}

/// Where the lines of `aside` go on the transcript `words` is of: the lines
/// to store, and what that amounts to.
fn placed(words: &Words, aside: &Reviewed) -> (Vec<Kept>, Weighed) {
    let same = aside.is_on(words.machine);
    let mut found: Vec<(Kept, &Kept)> = Vec::new();
    let mut weighed = Weighed {
        fits: 0,
        unchecked: 0,
        shaped: 0,
        left: Vec::new(),
        replaces: false,
    };
    let leave = |left: &mut Vec<Left>, line: &Kept| {
        if line.is_work() {
            left.push(Left {
                text: line.text.clone(),
                speaker: line.speaker.clone(),
                heard: line.heard.clone(),
            });
        }
    };
    for line in &aside.lines {
        let n = line.end.saturating_sub(line.first);
        let at = match (&line.heard, line.heard_s) {
            _ if n == 0 => None,
            (Some(heard), Some(heard_s)) => words.find(heard, heard_s, n),
            // Nothing to check it by: it goes back only where it was, and
            // only on a transcript of the same sound by the same model.
            _ => (same && line.end <= words.all.len()).then_some(line.first),
        };
        match at {
            Some(first) => found.push((
                Kept {
                    first,
                    end: first + n,
                    text: line
                        .text
                        .as_ref()
                        .and_then(|t| words.corrected(first, first + n, t)),
                    speaker: line.speaker.clone(),
                    heard: None,
                    heard_s: None,
                },
                line,
            )),
            None => leave(&mut weighed.left, line),
        }
    }
    found.sort_by_key(|(kept, _)| kept.first);

    // Between the lines that go back, the machine's segments stand; a part
    // of a segment that a line has cut into becomes a line of its own.
    let mut all = Vec::new();
    let mut at = 0;
    let fill = |all: &mut Vec<Kept>, from: usize, to: usize| {
        if from >= to {
            return;
        }
        for (_, a, b) in words.drawn_from(from, to) {
            all.push(Kept {
                first: (*a).max(from),
                end: (*b).min(to),
                text: None,
                speaker: None,
                heard: None,
                heard_s: None,
            });
        }
    };
    for (kept, line) in found {
        // Two lines found on the same words: the first stands.
        if kept.first < at {
            leave(&mut weighed.left, line);
            continue;
        }
        fill(&mut all, at, kept.first);
        at = kept.end;
        if line.is_work() {
            weighed.fits += 1;
            weighed.unchecked += usize::from(line.heard.is_none() || line.heard_s.is_none());
        } else {
            weighed.shaped += 1;
        }
        all.push(kept);
    }
    fill(&mut all, at, words.all.len());
    (words.to_keep(all), weighed)
}

/// What [`put_back`] would do with the set-aside work called `name`. Nothing
/// is written.
pub fn weigh(dir: &Path, source_id: &str, name: &str) -> Result<Weighed> {
    open(dir, source_id)?.weigh(name)
}

/// Puts the set-aside work called `name` back on a source's transcript as
/// it now is. A line goes back only where the machine's words it was made
/// of still stand at about the same moment; the rest is answered in
/// [`Weighed::left`], and the file stays for it. Work on the transcript now
/// is set aside in its turn, so this can be undone the same way.
pub fn put_back(dir: &Path, source_id: &str, name: &str) -> Result<(Weighed, Vec<Line>)> {
    open(dir, source_id)?.put_back(name)
}

/// Deletes a source's machine transcript in `dir` and sets the reviewer's
/// work on it aside: it was about words that are gone.
pub fn forget(dir: &Path, source_id: &str) -> Result<()> {
    set_aside(dir, source_id)?;
    remove_if_present(&folder(dir).join(format!("{source_id}.json.tmp")))?;
    Transcript::remove(dir, source_id)
}

/// The machine's words counted from 0 across the whole transcript.
struct Words<'a> {
    machine: &'a Transcript,
    all: Vec<&'a Word>,
    /// For each segment that has words, its place in the transcript and the
    /// count of its first word and of one past its last.
    segments: Vec<(usize, usize, usize)>,
}

impl<'a> Words<'a> {
    fn of(machine: &'a Transcript) -> Self {
        let mut all = Vec::new();
        let mut segments = Vec::new();
        for (i, segment) in machine.segments.iter().enumerate() {
            // A segment with no words cannot be pointed at; the speech
            // adapter makes none.
            if segment.words.is_empty() {
                continue;
            }
            let first = all.len();
            all.extend(segment.words.iter());
            segments.push((i, first, all.len()));
        }
        Words {
            machine,
            all,
            segments,
        }
    }

    /// The segments that words `first..end` are drawn from.
    fn drawn_from(&self, first: usize, end: usize) -> impl Iterator<Item = &(usize, usize, usize)> {
        self.segments
            .iter()
            .filter(move |(_, a, b)| *a < end && first < *b)
    }

    /// What the machine heard in words `first..end`.
    fn text(&self, first: usize, end: usize) -> String {
        if let Some((i, _, _)) = self
            .segments
            .iter()
            .find(|(_, a, b)| *a == first && *b == end)
        {
            return self.machine.segments[*i].text.clone();
        }
        self.said(first, end).join(self.joiner())
    }

    fn said(&self, first: usize, end: usize) -> Vec<String> {
        self.all[first..end]
            .iter()
            .map(|w| w.text.clone())
            .collect()
    }

    fn joiner(&self) -> &'static str {
        if written_with_spaces(&self.machine.language) {
            " "
        } else {
            ""
        }
    }

    /// Every line, touched or not, in order: the kept lines and, between
    /// them, the machine's segments. An error if `kept` does not fit the
    /// transcript.
    fn whole(&self, kept: &[Kept]) -> Result<Vec<Kept>> {
        let bad = |detail: String| Error::BadCase(format!("reviewed transcript: {detail}"));
        let mut out = Vec::new();
        let mut kept = kept.iter().peekable();
        let mut at = 0;
        let mut segments = self.segments.iter().peekable();
        while at < self.all.len() {
            while segments.next_if(|(_, _, b)| *b <= at).is_some() {}
            match kept.peek() {
                Some(line) if line.first == at => {
                    if line.end <= line.first || line.end > self.all.len() {
                        return Err(bad(format!(
                            "a line of words {} to {} does not fit",
                            line.first, line.end
                        )));
                    }
                    if line.text.as_ref().is_some_and(|t| t.trim().is_empty()) {
                        return Err(bad(format!("the line at word {at} has empty text")));
                    }
                    out.push((*line).clone());
                    at = line.end;
                    kept.next();
                }
                next => {
                    // Untouched words stand as the machine's segment, whole.
                    let Some((_, a, b)) = segments.peek().filter(|(_, a, _)| *a == at) else {
                        return Err(bad(format!("word {at} belongs to no line")));
                    };
                    if next.is_some_and(|line| line.first < *b) {
                        return Err(bad(format!("word {a} belongs to no line")));
                    }
                    out.push(Kept {
                        first: *a,
                        end: *b,
                        text: None,
                        speaker: None,
                        heard: None,
                        heard_s: None,
                    });
                    at = *b;
                }
            }
        }
        if let Some(line) = kept.next() {
            return Err(bad(format!(
                "the line at word {} is out of order or past the end",
                line.first
            )));
        }
        Ok(out)
    }

    /// What the machine heard in words `first..end`, as a kept line records
    /// it.
    fn heard(&self, first: usize, end: usize) -> String {
        self.said(first, end).join(self.joiner())
    }

    /// Where the `n` words that read `heard` and began at `heard_s` seconds
    /// now stand: the one place where those words begin at about that
    /// moment. The same words said at another time are not it.
    fn find(&self, heard: &str, heard_s: f64, n: usize) -> Option<usize> {
        let len = self.all.len();
        if n == 0 || n > len {
            return None;
        }
        let mut places = (0..=len - n).filter(|&at| {
            let word = self.all[at];
            (word.start_s - heard_s).abs() <= SAME_MOMENT_S
                && heard.starts_with(&word.text)
                && self.heard(at, at + n) == heard
        });
        let first = places.next()?;
        places.next().is_none().then_some(first)
    }

    /// The lines of `all` that are to be stored, each with the machine's
    /// words it is made of as they now read.
    fn to_keep(&self, all: Vec<Kept>) -> Vec<Kept> {
        all.into_iter()
            .filter(|l| !self.untouched(l))
            .map(|mut l| {
                l.heard = Some(self.heard(l.first, l.end));
                l.heard_s = Some(self.all[l.first].start_s);
                l
            })
            .collect()
    }

    /// Whether `line` says nothing the machine's transcript does not.
    fn untouched(&self, line: &Kept) -> bool {
        line.text.is_none()
            && line.speaker.is_none()
            && self
                .segments
                .iter()
                .any(|(_, a, b)| *a == line.first && *b == line.end)
    }

    /// `text` as it is to be kept: tidied, and `None` if it is what the
    /// machine has for these words anyway.
    fn corrected(&self, first: usize, end: usize, text: &str) -> Option<String> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let machine = self.text(first, end);
        let same = text == machine.split_whitespace().collect::<Vec<_>>().join(" ");
        (!text.is_empty() && !same).then_some(text)
    }

    fn line(&self, kept: &Kept, speakers: &[Speaker]) -> Line {
        let (first, end) = (kept.first, kept.end);
        let machine_text = self.text(first, end);
        let mut start_s = self.all[first].start_s;
        let mut end_s = self.all[end - 1].end_s;
        let mut unsure = false;
        for (i, a, b) in self.drawn_from(first, end) {
            let segment = &self.machine.segments[*i];
            // A line that begins or ends where a segment does takes the
            // segment's own time there, as the machine gave it.
            if *a == first {
                start_s = segment.start_s;
            }
            if *b == end {
                end_s = segment.end_s;
            }
            unsure |= segment.confidence < LOW_CONFIDENCE;
        }
        let words = match &kept.text {
            Some(text) => text.split_whitespace().map(str::to_string).collect(),
            None => self.said(first, end),
        };
        Line {
            first,
            end,
            start_s,
            end_s: end_s.max(start_s),
            text: kept.text.clone().unwrap_or_else(|| machine_text.clone()),
            words,
            machine_text,
            edited: kept.text.is_some(),
            speaker: kept
                .speaker
                .clone()
                .filter(|id| speakers.iter().any(|s| s.id == *id)),
            low: unsure && kept.text.is_none(),
        }
    }
}

/// One source's transcript as the reviewer has it: the machine's words with
/// the reviewer's lines on top, read once. Whatever is asked of a reviewed
/// transcript is asked of this, and it is the one place that writes one.
pub struct Review {
    dir: PathBuf,
    machine: Transcript,
    /// The reviewer's lines on this transcript, in order; none if there are
    /// none or they were made on top of another transcript.
    kept: Vec<Kept>,
    /// Whether there is a file of work made on top of another transcript:
    /// passed over when reading, set aside by the next change.
    stale: bool,
    speakers: Vec<Speaker>,
}

impl Review {
    /// The transcript of a source in the case in `dir`; `None` if it has not
    /// been started. Nothing is written.
    pub fn open(dir: &Path, source_id: &str) -> Result<Option<Review>> {
        let Some(machine) = Transcript::open(dir, source_id)? else {
            return Ok(None);
        };
        Review::on(dir, machine, &Case::open(dir)?.speakers).map(Some)
    }

    /// [`Review::open`] for a caller that has read the machine transcript
    /// and the case's speakers already.
    pub fn on(dir: &Path, machine: Transcript, speakers: &[Speaker]) -> Result<Review> {
        let reviewed = Reviewed::open(dir, &machine.source_id)?;
        let stale = reviewed.as_ref().is_some_and(|r| !r.is_on(&machine));
        Ok(Review {
            dir: dir.to_path_buf(),
            kept: reviewed
                .filter(|_| !stale)
                .map_or_else(Vec::new, |r| r.lines),
            stale,
            machine,
            speakers: speakers.to_vec(),
        })
    }

    /// The machine's transcript underneath.
    pub fn into_machine(self) -> Transcript {
        self.machine
    }

    fn source_id(&self) -> &str {
        &self.machine.source_id
    }

    /// `kept` as lines to show; an error if it does not fit the transcript.
    fn shown(&self, words: &Words, kept: &[Kept]) -> Result<Vec<Line>> {
        Ok(words
            .whole(kept)?
            .iter()
            .map(|line| words.line(line, &self.speakers))
            .collect())
    }

    /// The lines as the reviewer has them.
    pub fn lines(&self) -> Result<Vec<Line>> {
        self.shown(&Words::of(&self.machine), &self.kept)
    }

    /// The line that begins with word `first`, as something a flag can keep.
    pub fn quote_of(&self, first: usize) -> Result<Quote> {
        let line = self
            .lines()?
            .into_iter()
            .find(|l| l.first == first)
            .ok_or_else(|| Error::BadCase(format!("no line begins at word {first}")))?;
        Ok(Quote {
            source_id: self.source_id().to_string(),
            first: line.first,
            end: line.end,
            heard: Words::of(&self.machine).heard(line.first, line.end),
            text: line.text,
        })
    }

    /// What `quote` says now and whether any of it is the reviewer's own
    /// wording; `None` if the machine's words are no longer the ones it was
    /// made on.
    fn quoted(&self, quote: &Quote) -> Result<Option<(String, bool)>> {
        let words = Words::of(&self.machine);
        let same = quote.first < quote.end
            && quote.end <= words.all.len()
            && words.heard(quote.first, quote.end) == quote.heard;
        if !same {
            return Ok(None);
        }
        let covering: Vec<Line> = self
            .lines()?
            .into_iter()
            .filter(|l| l.first < quote.end && quote.first < l.end)
            .collect();
        let text: Vec<&str> = covering.iter().map(|l| l.text.as_str()).collect();
        Ok(Some((
            text.join(words.joiner()),
            covering.iter().any(|l| l.edited),
        )))
    }

    /// Makes `kept` the reviewer's lines and answers them as shown: the one
    /// place a reviewed transcript is written. They are checked first, as
    /// strictly as a file read from disk. Work made on another transcript is
    /// set aside, and with `aside` so is the work on this one; the answer
    /// says whether any was. If the new lines cannot be saved, what was set
    /// aside is put back in use.
    fn store(&mut self, kept: Vec<Kept>, aside: bool) -> Result<(Vec<Line>, bool)> {
        let shown = self.shown(&Words::of(&self.machine), &kept)?;
        let (dir, id) = (self.dir.clone(), self.source_id().to_string());
        let moved = if aside || self.stale {
            set_aside_to(&dir, &id)?
        } else {
            None
        };
        let saved = if kept.is_empty() {
            remove_if_present(&Reviewed::path(&dir, &id))
        } else if moved.is_some() || kept != self.kept {
            Reviewed {
                schema_version: SCHEMA_VERSION,
                source_id: id.clone(),
                sha256: self.machine.sha256.clone(),
                model: self.machine.model.clone(),
                language: self.machine.language.clone(),
                lines: kept.clone(),
            }
            .save(&dir)
        } else {
            Ok(())
        };
        if let Err(e) = saved {
            if let Some(moved) = &moved {
                let _ = fs::rename(moved, Reviewed::path(&dir, &id));
            }
            return Err(e);
        }
        self.kept = kept;
        self.stale = false;
        Ok((shown, moved.is_some()))
    }

    /// Makes one change to the reviewer's lines and saves it. `f` is given
    /// every line, touched or not, and may alter the list.
    fn change(
        &mut self,
        f: impl FnOnce(&Words, &mut Vec<Kept>, &[Speaker]) -> Result<()>,
    ) -> Result<Vec<Line>> {
        let kept = {
            let words = Words::of(&self.machine);
            let mut all = words.whole(&self.kept)?;
            f(&words, &mut all, &self.speakers)?;
            words.to_keep(all)
        };
        Ok(self.store(kept, false)?.0)
    }

    /// What [`Review::put_back`] would do. Nothing is written.
    fn weigh(&self, name: &str) -> Result<Weighed> {
        let (_, aside) = aside(&self.dir, self.source_id(), name)?;
        let (_, mut weighed) = placed(&Words::of(&self.machine), &aside);
        weighed.replaces = has_work(&self.dir, self.source_id());
        Ok(weighed)
    }

    fn put_back(&mut self, name: &str) -> Result<(Weighed, Vec<Line>)> {
        let (path, aside) = aside(&self.dir, self.source_id(), name)?;
        let (kept, mut weighed) = placed(&Words::of(&self.machine), &aside);
        if weighed.fits + weighed.shaped == 0 {
            return Err(Error::BadCase(
                "none of that work fits the transcript as it now is".to_string(),
            ));
        }
        let (shown, replaced) = self.store(kept, true)?;
        weighed.replaces = replaced;
        if weighed.left.is_empty() {
            // All of it is in use again, so it is no longer offered; the file
            // itself is kept. If it cannot be renamed it is only offered again.
            let _ = fs::rename(&path, path.with_file_name(name.replace(ASIDE, PUT_BACK)));
        }
        Ok((weighed, shown))
    }
}

/// The transcript of a source, which must have been started.
fn open(dir: &Path, source_id: &str) -> Result<Review> {
    Review::open(dir, source_id)?
        .ok_or_else(|| Error::BadCase(format!("{source_id} has no transcript")))
}

/// The lines of a source's transcript in the case in `dir`; none if it has
/// not been started. Nothing is written.
pub fn lines_of(dir: &Path, source_id: &str) -> Result<Vec<Line>> {
    match Review::open(dir, source_id)? {
        Some(review) => review.lines(),
        None => Ok(Vec::new()),
    }
}

/// The line that begins with word `first` of a source's transcript, as
/// something a flag can keep.
pub fn quote_of(dir: &Path, source_id: &str, first: usize) -> Result<Quote> {
    open(dir, source_id)?.quote_of(first)
}

/// What each of `quotes` says now, and whether any of it is the reviewer's
/// own wording, in the same order. Each transcript is read once, however
/// many of the quotes are from it.
///
/// While the machine's words are the ones a flag was made on, this is the
/// current text of the lines that cover them, so that a correction made
/// after flagging is quoted as corrected. If the transcript has been made
/// again or has gone, it is the text kept with the flag.
pub fn quoted(dir: &Path, quotes: &[&Quote]) -> Result<Vec<(String, bool)>> {
    let mut read: Vec<(&str, Option<Review>)> = Vec::new();
    let mut out = Vec::new();
    for quote in quotes {
        let at = match read.iter().position(|(id, _)| *id == quote.source_id) {
            Some(at) => at,
            None => {
                read.push((&quote.source_id, Review::open(dir, &quote.source_id)?));
                read.len() - 1
            }
        };
        let now = match &read[at].1 {
            Some(review) => review.quoted(quote)?,
            None => None,
        };
        out.push(now.unwrap_or_else(|| (quote.text.clone(), false)));
    }
    Ok(out)
}

/// Makes one change to the reviewer's lines of a source and saves it.
fn change(
    dir: &Path,
    source_id: &str,
    f: impl FnOnce(&Words, &mut Vec<Kept>, &[Speaker]) -> Result<()>,
) -> Result<Vec<Line>> {
    open(dir, source_id)?.change(f)
}

/// Where the line that begins with word `first` is in `all`.
fn find(all: &[Kept], first: usize) -> Result<usize> {
    all.iter()
        .position(|l| l.first == first)
        .ok_or_else(|| Error::BadCase(format!("no line begins at word {first}")))
}

/// Corrects the text of the line that begins with word `first`. With `None`,
/// empty text, or the machine's own text, the machine's stands again.
pub fn set_text(
    dir: &Path,
    source_id: &str,
    first: usize,
    text: Option<&str>,
) -> Result<Vec<Line>> {
    change(dir, source_id, |words, all, _| {
        let at = find(all, first)?;
        let line = &mut all[at];
        line.text = text.and_then(|t| words.corrected(line.first, line.end, t));
        Ok(())
    })
}

/// Labels each line that begins with one of `firsts` as said by `speaker`,
/// an id from the case, or with `None` takes the label off.
pub fn set_speaker(
    dir: &Path,
    source_id: &str,
    firsts: &[usize],
    speaker: Option<&str>,
) -> Result<Vec<Line>> {
    change(dir, source_id, |_, all, speakers| {
        if let Some(id) = speaker.filter(|id| !speakers.iter().any(|s| s.id == *id)) {
            return Err(Error::BadCase(format!("no speaker with id {id}")));
        }
        for &first in firsts {
            let at = find(all, first)?;
            all[at].speaker = speaker.map(str::to_string);
        }
        Ok(())
    })
}

/// Splits the line that begins with word `first` in two, the second starting
/// with word `before` of the line as shown (see [`Line::words`]).
///
/// A line whose text is the machine's is cut at exactly that word. One the
/// reviewer has rewritten no longer matches the machine's words one for one,
/// so it is cut at the machine word the same share of the way through, and
/// each half keeps its part of the reviewer's text.
pub fn split(dir: &Path, source_id: &str, first: usize, before: usize) -> Result<Vec<Line>> {
    change(dir, source_id, |words, all, _| {
        let at = find(all, first)?;
        let line = all[at].clone();
        let timed = line.end - line.first;
        if timed < 2 {
            return Err(Error::BadCase(
                "a line of one timed word cannot be split".to_string(),
            ));
        }
        let outside = || Error::BadCase(format!("the line cannot be split before word {before}"));
        let (cut, texts) = match &line.text {
            None => {
                if before == 0 || before >= timed {
                    return Err(outside());
                }
                (line.first + before, None)
            }
            Some(text) => {
                let shown: Vec<&str> = text.split_whitespace().collect();
                if before == 0 || before >= shown.len() {
                    return Err(outside());
                }
                let share = (before * timed) as f64 / shown.len() as f64;
                let cut = line.first + (share.round() as usize).clamp(1, timed - 1);
                let halves = (shown[..before].join(" "), shown[before..].join(" "));
                (cut, Some(halves))
            }
        };
        let text_of =
            |first, end, text: Option<&String>| text.and_then(|t| words.corrected(first, end, t));
        let halves = [
            Kept {
                first: line.first,
                end: cut,
                text: text_of(line.first, cut, texts.as_ref().map(|t| &t.0)),
                speaker: line.speaker.clone(),
                heard: None,
                heard_s: None,
            },
            Kept {
                first: cut,
                end: line.end,
                text: text_of(cut, line.end, texts.as_ref().map(|t| &t.1)),
                speaker: line.speaker,
                heard: None,
                heard_s: None,
            },
        ];
        all.splice(at..=at, halves);
        Ok(())
    })
}

/// Joins the line that begins with word `first` to the one after it. The
/// joined line is the first one's speaker's, or the second's if the first
/// had none.
pub fn merge(dir: &Path, source_id: &str, first: usize) -> Result<Vec<Line>> {
    change(dir, source_id, |words, all, _| {
        let at = find(all, first)?;
        if at + 1 == all.len() {
            return Err(Error::BadCase(
                "there is no line after this one".to_string(),
            ));
        }
        let (a, b) = (all[at].clone(), all[at + 1].clone());
        let text = (a.text.is_some() || b.text.is_some()).then(|| {
            let shown = |l: &Kept| l.text.clone().unwrap_or_else(|| words.text(l.first, l.end));
            format!("{} {}", shown(&a), shown(&b))
        });
        let joined = Kept {
            first: a.first,
            end: b.end,
            text: text.and_then(|t| words.corrected(a.first, b.end, &t)),
            speaker: a.speaker.or(b.speaker),
            heard: None,
            heard_s: None,
        };
        all.splice(at..=at + 1, [joined]);
        Ok(())
    })
}
