//! A case: a folder holding `case.json` and the files derived from its sources.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::media::ChannelChoice;
use crate::sync::SyncResult;
use crate::{Error, Result};

const SCHEMA_VERSION: u32 = 1;
/// Longest id made from a file name, not counting the number that may follow.
/// Ids become file names, whose length is limited.
const MAX_SLUG_LEN: usize = 64;
pub(crate) const CASE_FILE: &str = "case.json";

/// One source video, identified by its fingerprint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceFile {
    pub id: String,
    pub path: PathBuf,
    pub file_name: String,
    pub size_bytes: u64,
    pub modified_unix: i64,
    pub sha256: String,
    pub duration_s: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    pub channel: ChannelChoice,
}

/// One thing that was done to the case.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    /// RFC 3339 UTC.
    pub at: String,
    pub app_version: String,
    pub action: String,
    pub detail: String,
}

/// A copy of a source made for playback, kept in `derived/playback`. It is
/// only ever shown; times and fingerprints refer to the source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaybackCopy {
    /// The source id, a dot and an extension.
    pub file_name: String,
    pub width: u32,
    pub height: u32,
    /// The ffmpeg encoder that made it.
    pub encoder: String,
    /// RFC 3339 UTC.
    pub made: String,
}

/// The clock time read off one frame of one source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WallClock {
    pub source_id: String,
    /// Seconds into that source's own file.
    pub local_s: f64,
    /// The time shown there, as `YYYY-MM-DDTHH:MM:SS`, in whatever zone the
    /// recorder was set to.
    pub at: String,
}

/// Someone heard in the recordings, as the reviewer names them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Speaker {
    /// `s1`, `s2` and so on; what transcript lines refer to.
    pub id: String,
    pub name: String,
}

/// Words of a transcript that a flag was made from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    /// The source whose transcript they are in.
    pub source_id: String,
    /// The machine's words, counted as in the reviewer's lines.
    pub first: usize,
    pub end: usize,
    /// Those words as the machine had them when the flag was made. This is
    /// how a transcript that has been made again is told from the one the
    /// flag was made on.
    pub heard: String,
    /// The line as it was shown then.
    pub text: String,
}

/// A moment the reviewer has marked, with their note.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flag {
    /// `f1`, `f2` and so on.
    pub id: String,
    /// The moment, as a position in one source's own file: it holds however
    /// the timeline is later rearranged.
    pub source_id: String,
    pub local_s: f64,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<Quote>,
    /// RFC 3339 UTC.
    pub created: String,
}

/// The contents of `case.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Case {
    pub schema_version: u32,
    pub name: String,
    /// RFC 3339 UTC.
    pub created: String,
    pub sources: Vec<SourceFile>,
    /// `None` until the sources have been synced since their last change.
    pub sync: Option<SyncResult>,
    /// Hand-set starts by source id, in seconds after the first source's
    /// start; may be negative.
    pub manual_offsets: BTreeMap<String, f64>,
    /// Playback copies by source id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub playback_copies: BTreeMap<String, PlaybackCopy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_clock: Option<WallClock>,
    /// The language spoken, as a short code such as `en`, when the reviewer
    /// has said which; otherwise it is worked out from the audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// The people the reviewer has named, for labelling transcript lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speakers: Vec<Speaker>,
    /// How many speakers have ever been added. A removed speaker's id is
    /// never given out again: lines may still carry it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub speakers_made: u32,
    /// Moments the reviewer has marked. One whose source has been removed
    /// stays, though it has no place on the timeline.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<Flag>,
    /// How many flags have ever been added.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub flags_made: u32,
    pub log: Vec<LogEntry>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Case {
    /// Starts a case in `dir`, creating the folder if needed.
    pub fn create(dir: &Path, name: &str) -> Result<Case> {
        fs::create_dir_all(dir).map_err(|e| io_error(dir, e))?;
        let path = dir.join(CASE_FILE);
        if path.try_exists().map_err(|e| io_error(&path, e))? {
            return Err(Error::BadCase(format!(
                "a case already exists in {}",
                dir.display()
            )));
        }
        let case = Case {
            schema_version: SCHEMA_VERSION,
            name: name.to_string(),
            created: now_rfc3339(),
            sources: Vec::new(),
            sync: None,
            manual_offsets: BTreeMap::new(),
            playback_copies: BTreeMap::new(),
            wall_clock: None,
            language: None,
            speakers: Vec::new(),
            speakers_made: 0,
            flags: Vec::new(),
            flags_made: 0,
            log: Vec::new(),
        };
        case.save(dir)?;
        Ok(case)
    }

    /// Reads the case in `dir`.
    pub fn open(dir: &Path) -> Result<Case> {
        let path = dir.join(CASE_FILE);
        let bytes = fs::read(&path).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => {
                Error::BadCase(format!("no case found in {}", dir.display()))
            }
            _ => io_error(&path, e),
        })?;
        let bad = |detail: String| Error::BadCase(format!("{}: {detail}", path.display()));

        // The version is checked first: another schema may not parse as this one.
        let json: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| bad(e.to_string()))?;
        match json.get("schema_version").and_then(|v| v.as_u64()) {
            Some(v) if v == u64::from(SCHEMA_VERSION) => {}
            Some(v) => return Err(bad(format!("unsupported schema version {v}"))),
            None => return Err(bad("no schema version".to_string())),
        }
        let case: Case = serde_json::from_value(json).map_err(|e| bad(e.to_string()))?;
        // Ids become file names, so one such as `../x` must not get in.
        if let Some(id) = case.ids().find(|id| !is_valid_id(id)) {
            return Err(bad(format!("invalid source id {id:?}")));
        }
        // These become paths inside the case folder too.
        for (id, copy) in &case.playback_copies {
            if !is_copy_name(&copy.file_name, id) {
                return Err(bad(format!(
                    "invalid playback file name {:?}",
                    copy.file_name
                )));
            }
        }
        if let Some(language) = case.language.as_deref().filter(|l| !is_language(l)) {
            return Err(bad(format!("invalid language {language:?}")));
        }
        if let Some(clock) = &case.wall_clock {
            if !is_clock_time(&clock.at) {
                return Err(bad(format!("invalid clock time {:?}", clock.at)));
            }
        }
        for (i, speaker) in case.speakers.iter().enumerate() {
            let known = is_numbered(&speaker.id, 's', case.speakers_made);
            if !known || case.speakers[..i].iter().any(|s| s.id == speaker.id) {
                return Err(bad(format!("invalid speaker id {:?}", speaker.id)));
            }
        }
        for (i, flag) in case.flags.iter().enumerate() {
            let known = is_numbered(&flag.id, 'f', case.flags_made);
            if !known || case.flags[..i].iter().any(|f| f.id == flag.id) {
                return Err(bad(format!("invalid flag id {:?}", flag.id)));
            }
            // A flag may outlive its source, but its ids still become paths.
            let ids = [
                Some(&flag.source_id),
                flag.quote.as_ref().map(|q| &q.source_id),
            ];
            if let Some(id) = ids.into_iter().flatten().find(|id| !is_valid_id(id)) {
                return Err(bad(format!("invalid source id {id:?}")));
            }
            let placed = flag.local_s.is_finite() && flag.local_s >= 0.0;
            if !placed || flag.quote.as_ref().is_some_and(|q| q.end <= q.first) {
                return Err(bad(format!("flag {} points nowhere", flag.id)));
            }
        }
        Ok(case)
    }

    /// Writes `case.json` in `dir`, replacing it in one step. A case that could
    /// not be read back is [`Error::BadCase`], and the old file stays.
    pub fn save(&self, dir: &Path) -> Result<()> {
        let path = dir.join(CASE_FILE);
        let tmp = dir.join("case.json.tmp");
        let bad = |e: serde_json::Error| Error::BadCase(format!("{}: {e}", path.display()));
        let mut json = serde_json::to_vec_pretty(self).map_err(bad)?;
        json.push(b'\n');
        // JSON has no NaN or infinity: they are written as null without an error.
        serde_json::from_slice::<Case>(&json).map_err(bad)?;

        let mut file = create_fresh(&tmp)?;
        file.write_all(&json)
            .and_then(|()| file.sync_all())
            .map_err(|e| io_error(&tmp, e))?;
        // Windows cannot rename a file that is still open.
        drop(file);
        fs::rename(&tmp, &path).map_err(|e| io_error(&path, e))
    }

    /// An id for the source at `path`, made from its file name and unused in
    /// this case.
    pub fn new_source_id(&self, path: &Path) -> String {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let mut slug = stem
            .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
            .filter(|run| !run.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        // Only ASCII is left in it, so it can be cut anywhere.
        slug.truncate(MAX_SLUG_LEN);
        slug.truncate(slug.trim_end_matches('-').len());
        if slug.is_empty() {
            slug.push_str("source");
        }

        let mut id = slug.clone();
        let mut n = 2;
        while self.has_source(&id) {
            id = format!("{slug}-{n}");
            n += 1;
        }
        id
    }

    /// Forgets a source; false if there is none with this id.
    pub fn remove_source(&mut self, id: &str) -> bool {
        if !self.has_source(id) {
            return false;
        }
        self.sources.retain(|s| s.id != id);
        self.manual_offsets.remove(id);
        self.playback_copies.remove(id);
        if self.wall_clock.as_ref().is_some_and(|c| c.source_id == id) {
            self.wall_clock = None;
        }
        self.sync = None;
        true
    }

    /// Records the clock time `at` (`YYYY-MM-DDTHH:MM:SS`) shown `local_s`
    /// seconds into a source, in place of any earlier reading.
    pub fn set_wall_clock(&mut self, id: &str, local_s: f64, at: &str) -> Result<()> {
        if !self.has_source(id) {
            return Err(Error::BadCase(format!("no source with id {id}")));
        }
        if !local_s.is_finite() || local_s < 0.0 {
            return Err(Error::BadCase(format!(
                "{local_s} is not a position in {id}"
            )));
        }
        if !is_clock_time(at) {
            return Err(Error::BadCase(format!(
                "{at:?} is not a time written as YYYY-MM-DDTHH:MM:SS"
            )));
        }
        self.wall_clock = Some(WallClock {
            source_id: id.to_string(),
            local_s,
            at: at.to_string(),
        });
        Ok(())
    }

    /// Records the playback copy of a source, which is expected at
    /// [`Case::playback_path`] with the same extension.
    pub fn set_playback_copy(&mut self, id: &str, copy: PlaybackCopy) -> Result<()> {
        if !self.has_source(id) {
            return Err(Error::BadCase(format!("no source with id {id}")));
        }
        if !is_copy_name(&copy.file_name, id) {
            return Err(Error::BadCase(format!(
                "invalid playback file name {:?}",
                copy.file_name
            )));
        }
        self.playback_copies.insert(id.to_string(), copy);
        Ok(())
    }

    /// Where a playback copy named `file_name` is kept.
    pub fn playback_path(dir: &Path, file_name: &str) -> PathBuf {
        dir.join("derived").join("playback").join(file_name)
    }

    /// Places a source by hand, `offset_s` seconds after the first source's
    /// start. The sync is cleared so that it is solved again.
    pub fn set_manual_offset(&mut self, id: &str, offset_s: f64) -> Result<()> {
        if !self.has_source(id) {
            return Err(Error::BadCase(format!("no source with id {id}")));
        }
        // JSON cannot hold them: the saved case would not open again.
        if !offset_s.is_finite() {
            return Err(Error::BadCase(format!(
                "offset for {id} is not a finite number"
            )));
        }
        self.manual_offsets.insert(id.to_string(), offset_s);
        self.sync = None;
        Ok(())
    }

    /// Undoes [`Case::set_manual_offset`]; false if the source was not placed
    /// by hand.
    pub fn clear_manual_offset(&mut self, id: &str) -> bool {
        let cleared = self.manual_offsets.remove(id).is_some();
        if cleared {
            self.sync = None;
        }
        cleared
    }

    /// Where the derived audio of a source is kept.
    /// Adds a speaker called `name` and answers their id. An empty name, or
    /// one already in use (whatever its capitals), is [`Error::BadCase`].
    pub fn add_speaker(&mut self, name: &str) -> Result<String> {
        let name = self.free_name(name, None)?;
        self.speakers_made += 1;
        let id = format!("s{}", self.speakers_made);
        self.speakers.push(Speaker {
            id: id.clone(),
            name,
        });
        Ok(id)
    }

    /// Gives a speaker another name, under the rules of [`Case::add_speaker`].
    pub fn rename_speaker(&mut self, id: &str, name: &str) -> Result<()> {
        let name = self.free_name(name, Some(id))?;
        match self.speakers.iter_mut().find(|s| s.id == id) {
            Some(speaker) => speaker.name = name,
            None => return Err(Error::BadCase(format!("no speaker with id {id}"))),
        }
        Ok(())
    }

    /// Forgets a speaker; false if there is none with this id. Lines that
    /// carried the label are shown without one.
    pub fn remove_speaker(&mut self, id: &str) -> bool {
        let before = self.speakers.len();
        self.speakers.retain(|s| s.id != id);
        self.speakers.len() < before
    }

    /// `name` tidied, if no speaker other than `but` has it.
    fn free_name(&self, name: &str, but: Option<&str>) -> Result<String> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(Error::BadCase("a speaker needs a name".to_string()));
        }
        let taken = self
            .speakers
            .iter()
            .any(|s| Some(s.id.as_str()) != but && s.name.to_lowercase() == name.to_lowercase());
        if taken {
            return Err(Error::BadCase(format!(
                "there is already a speaker called {name}"
            )));
        }
        Ok(name)
    }

    /// Marks the moment `local_s` seconds into a source, with the reviewer's
    /// note and, if it was made from a transcript line, that line. Answers
    /// the flag's id. A moment outside the recording is [`Error::BadCase`].
    pub fn add_flag(
        &mut self,
        source_id: &str,
        local_s: f64,
        note: &str,
        quote: Option<Quote>,
    ) -> Result<String> {
        let source = self
            .sources
            .iter()
            .find(|s| s.id == source_id)
            .ok_or_else(|| Error::BadCase(format!("no source with id {source_id}")))?;
        if !(local_s.is_finite() && local_s >= 0.0 && local_s <= source.duration_s) {
            return Err(Error::BadCase(format!(
                "{local_s} s is not a moment in {}",
                source.file_name
            )));
        }
        self.flags_made += 1;
        let id = format!("f{}", self.flags_made);
        self.flags.push(Flag {
            id: id.clone(),
            source_id: source_id.to_string(),
            local_s,
            note: note.trim().to_string(),
            quote,
            created: now_rfc3339(),
        });
        Ok(id)
    }

    /// Replaces a flag's note.
    pub fn set_flag_note(&mut self, id: &str, note: &str) -> Result<()> {
        match self.flags.iter_mut().find(|f| f.id == id) {
            Some(flag) => flag.note = note.trim().to_string(),
            None => return Err(Error::BadCase(format!("no flag with id {id}"))),
        }
        Ok(())
    }

    /// Takes a flag away; false if there is none with this id.
    pub fn remove_flag(&mut self, id: &str) -> bool {
        let before = self.flags.len();
        self.flags.retain(|f| f.id != id);
        self.flags.len() < before
    }

    /// Says which language is spoken, or with `None` leaves it to be worked
    /// out. One that is not a two or three letter code is [`Error::BadCase`].
    pub fn set_language(&mut self, language: Option<&str>) -> Result<()> {
        if let Some(language) = language.filter(|l| !is_language(l)) {
            return Err(Error::BadCase(format!("invalid language {language:?}")));
        }
        self.language = language.map(str::to_string);
        Ok(())
    }

    pub fn audio_path(dir: &Path, source_id: &str) -> PathBuf {
        dir.join("derived")
            .join("audio")
            .join(format!("{source_id}.wav"))
    }

    /// Deletes every playback copy of a source in `dir`, finished or not, and
    /// forgets the one on record.
    pub fn remove_playback(&mut self, dir: &Path, id: &str) -> Result<()> {
        self.playback_copies.remove(id);
        let folder = dir.join("derived").join("playback");
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io_error(&folder, e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| io_error(&folder, e))?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if is_copy_name(name.strip_suffix(".part").unwrap_or(&name), id) {
                remove_if_present(&entry.path())?;
            }
        }
        Ok(())
    }

    fn has_source(&self, id: &str) -> bool {
        self.sources.iter().any(|s| s.id == id)
    }

    /// Every source id written anywhere in the case.
    fn ids(&self) -> impl Iterator<Item = &String> {
        let synced = self.sync.iter().flat_map(|sync| {
            let placed = sync
                .placements
                .iter()
                .flat_map(|p| [&p.source_id, &p.track_id].into_iter().chain(&p.synced_via));
            let tracked = sync
                .tracks
                .iter()
                .flat_map(|t| std::iter::once(&t.id).chain(&t.source_ids));
            std::iter::once(&sync.reference_id)
                .chain(placed)
                .chain(tracked)
        });
        self.sources
            .iter()
            .map(|s| &s.id)
            .chain(self.manual_offsets.keys())
            .chain(self.playback_copies.keys())
            .chain(self.wall_clock.iter().map(|c| &c.source_id))
            .chain(synced)
    }
}

/// Whether `id` has the form that [`Case::new_source_id`] gives.
pub(crate) fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether `code` has the form of a language code: two or three lower-case
/// letters.
fn is_language(code: &str) -> bool {
    (2..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_lowercase())
}

/// Whether `name` is `id`, a dot and a short extension.
fn is_copy_name(name: &str, id: &str) -> bool {
    let extension = name
        .strip_prefix(id)
        .and_then(|rest| rest.strip_prefix('.'));
    extension.is_some_and(|e| {
        (1..=8).contains(&e.len())
            && e.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}

/// Whether `at` is a real date and time written as `YYYY-MM-DDTHH:MM:SS`.
fn is_clock_time(at: &str) -> bool {
    let b = at.as_bytes();
    let shaped = b.len() == 19
        && b.iter().enumerate().all(|(i, &c)| match i {
            4 | 7 => c == b'-',
            10 => c == b'T',
            13 | 16 => c == b':',
            _ => c.is_ascii_digit(),
        });
    if !shaped {
        return false;
    }
    let n = |range: std::ops::Range<usize>| at[range].parse::<u32>().unwrap_or(u32::MAX);
    let (year, month, day) = (n(0..4), n(5..7), n(8..10));
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    (1..=days).contains(&day) && n(11..13) < 24 && n(14..16) < 60 && n(17..19) < 60
}

/// Whether `id` is `letter` followed by a number from 1 to `made`.
fn is_numbered(id: &str, letter: char, made: u32) -> bool {
    id.strip_prefix(letter)
        .filter(|n| !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| n >= 1 && n <= made)
}

/// The clock time `seconds` after `at` (`YYYY-MM-DDTHH:MM:SS`), as
/// `YYYY-MM-DD HH:MM:SS`. No time zone is involved. `None` if `at` is not
/// such a time or the result is before 1970.
pub fn clock_plus(at: &str, seconds: i64) -> Option<String> {
    if !is_clock_time(at) {
        return None;
    }
    let n = |range: std::ops::Range<usize>| at[range].parse::<i64>().unwrap_or(0);
    let (year, month, day) = (n(0..4), n(5..7), n(8..10));
    // Days since 1970 from a date, in years that start on 1 March.
    let y = if month <= 2 { year - 1 } else { year };
    let (era, year_of_era) = (y.div_euclid(400), y.rem_euclid(400));
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let total = days * 86_400 + n(11..13) * 3600 + n(14..16) * 60 + n(17..19) + seconds;
    let shown = rfc3339(u64::try_from(total).ok()?);
    Some(shown[..19].replace('T', " "))
}

/// Creates a new file at `path` in place of whatever is there. A symlink is
/// replaced, not followed.
pub(crate) fn create_fresh(path: &Path) -> Result<File> {
    remove_if_present(path)?;
    File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| io_error(path, e))
}

/// Deletes the file at `path`, if there is one.
pub(crate) fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io_error(path, e)),
        _ => Ok(()),
    }
}

pub(crate) fn io_error(path: &Path, source: io::Error) -> Error {
    Error::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// The current time as `YYYY-MM-DDTHH:MM:SSZ`.
pub(crate) fn now_rfc3339() -> String {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    rfc3339(since_epoch.as_secs())
}

/// Formats seconds since the Unix epoch.
fn rfc3339(unix_s: u64) -> String {
    let (days, secs) = (unix_s / 86_400, unix_s % 86_400);
    // Gregorian date from a day count, in 400-year eras that start on 1 March
    // so that the leap day falls at the end of a year.
    let z = days + 719_468;
    let (era, day_of_era) = (z / 146_097, z % 146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // Months counted from March.
    let m = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * m + 2) / 5 + 1;
    let month = if m < 10 { m + 3 } else { m - 9 };
    let year = era * 400 + year_of_era + u64::from(month <= 2);

    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_times() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(951_827_696), "2000-02-29T12:34:56Z");
        assert_eq!(rfc3339(1_000_000_000), "2001-09-09T01:46:40Z");
        assert_eq!(rfc3339(1_798_761_599), "2026-12-31T23:59:59Z");
        // 2100 has no leap day.
        assert_eq!(rfc3339(4_107_542_400), "2100-03-01T00:00:00Z");
    }

    #[test]
    fn a_clock_time_is_moved_by_seconds() {
        let at = "2024-02-28T23:59:50";
        assert_eq!(clock_plus(at, 0).unwrap(), "2024-02-28 23:59:50");
        assert_eq!(clock_plus(at, 10).unwrap(), "2024-02-29 00:00:00");
        assert_eq!(clock_plus(at, 86_410).unwrap(), "2024-03-01 00:00:00");
        assert_eq!(clock_plus(at, -100).unwrap(), "2024-02-28 23:58:10");
        assert_eq!(
            clock_plus("2026-12-31T23:59:59", 1).unwrap(),
            "2027-01-01 00:00:00"
        );
        assert_eq!(
            clock_plus("2025-01-01T00:00:00", -1).unwrap(),
            "2024-12-31 23:59:59"
        );
        assert_eq!(clock_plus("23:59", 0), None);
        assert_eq!(clock_plus("1970-01-01T00:00:00", -1), None);
    }
}
