//! The app's own files, kept outside any case: the recent cases and settings.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// How many recent cases are remembered.
const MAX_RECENT: usize = 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    pub dir: PathBuf,
    pub name: String,
    /// Seconds since the epoch.
    pub opened_unix: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Where to look for ffmpeg and ffprobe before `PATH`.
    #[serde(default)]
    pub ffmpeg_dir: Option<PathBuf>,
    /// The speech model to transcribe with: one of the ids in `models`.
    #[serde(default)]
    pub model: Option<String>,
    /// Whether the app may ask GitHub if a newer version has been released.
    /// `None` until the user has answered; nothing is asked meanwhile.
    #[serde(default)]
    pub check_updates: Option<bool>,
}

/// The folder holding the app's own files.
#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The recent cases, latest first.
    pub fn recent(&self) -> Vec<Recent> {
        self.read("recent.json").unwrap_or_default()
    }

    /// Puts a case at the head of the recent cases.
    pub fn touch_recent(&self, dir: &Path, name: &str) -> io::Result<()> {
        let mut list = self.recent();
        list.retain(|r| r.dir != dir);
        let opened_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        list.insert(
            0,
            Recent {
                dir: dir.to_path_buf(),
                name: name.to_string(),
                opened_unix,
            },
        );
        list.truncate(MAX_RECENT);
        self.write("recent.json", &list)
    }

    /// Drops a case from the recent cases. The case itself is not touched.
    pub fn forget_recent(&self, dir: &Path) -> io::Result<()> {
        let mut list = self.recent();
        list.retain(|r| r.dir != dir);
        self.write("recent.json", &list)
    }

    pub fn settings(&self) -> Settings {
        self.read("settings.json").unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> io::Result<()> {
        self.write("settings.json", settings)
    }

    /// A file that is missing or cannot be understood reads as nothing: these
    /// files only hold conveniences.
    fn read<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let bytes = fs::read(self.dir.join(name)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn write<T: Serialize>(&self, name: &str, value: &T) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut json = serde_json::to_vec_pretty(value)?;
        json.push(b'\n');
        let tmp = self.dir.join(format!("{name}.tmp"));
        fs::write(&tmp, json)?;
        fs::rename(tmp, self.dir.join(name))
    }
}
