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
    pub log: Vec<LogEntry>,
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
        self.sync = None;
        true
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

    /// Where the derived audio of a source is kept.
    pub fn audio_path(dir: &Path, source_id: &str) -> PathBuf {
        dir.join("derived")
            .join("audio")
            .join(format!("{source_id}.wav"))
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
            .chain(synced)
    }
}

/// Whether `id` has the form that [`Case::new_source_id`] gives.
fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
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
}
