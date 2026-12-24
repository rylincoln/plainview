//! A JSON file with a `schema_version`, as the case folder keeps them:
//! `case.json`, a machine transcript, the reviewer's work on one. This is
//! the one place that says how such a file is read and how it is replaced.
//!
//! A file is never changed in place. The new contents are written beside it
//! as `<name>.tmp`, flushed to disk, and renamed over it, so that a crash or
//! a full disk leaves either the old file or the new one, whole.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::case::{create_fresh, io_error, remove_if_present};
use crate::{Error, Result};

/// The error for a file at `path` that is not what it should be.
pub fn bad(path: &Path, detail: impl std::fmt::Display) -> Error {
    Error::BadCase(format!("{}: {detail}", path.display()))
}

/// Where the new contents of the file at `path` are first written.
pub fn tmp_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Reads the file at `path`, which must say it is of schema `version`;
/// `None` if there is no such file.
///
/// The version is checked before anything else is made of the contents:
/// another schema may not parse as this one, or may parse as something it
/// is not.
pub fn read<T: DeserializeOwned>(path: &Path, version: u32) -> Result<Option<T>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_error(path, e)),
    };
    let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| bad(path, e))?;
    match json.get("schema_version").and_then(|v| v.as_u64()) {
        Some(v) if v == u64::from(version) => {}
        Some(v) => return Err(bad(path, format!("unsupported schema version {v}"))),
        None => return Err(bad(path, "no schema version")),
    }
    serde_json::from_value(json)
        .map(Some)
        .map_err(|e| bad(path, e))
}

/// Writes `value` as the file at `path`, replacing it in one step. A value
/// that could not be read back is [`Error::BadCase`], and the old file
/// stays: JSON has no NaN or infinity, which are written as null without an
/// error. The folder must exist.
pub fn save<T: Serialize + DeserializeOwned>(path: &Path, value: &T) -> Result<()> {
    let mut json = serde_json::to_vec_pretty(value).map_err(|e| bad(path, e))?;
    json.push(b'\n');
    serde_json::from_slice::<T>(&json).map_err(|e| bad(path, e))?;

    let tmp = tmp_of(path);
    let mut file = create_fresh(&tmp)?;
    file.write_all(&json)
        .and_then(|()| file.sync_all())
        .map_err(|e| io_error(&tmp, e))?;
    // Windows cannot rename a file that is still open.
    drop(file);
    fs::rename(&tmp, path).map_err(|e| io_error(path, e))
}

/// Deletes what an interrupted [`save`] of the file at `path` left behind.
pub fn remove_tmp(path: &Path) -> Result<()> {
    remove_if_present(&tmp_of(path))
}

/// Deletes the file at `path` and anything an interrupted [`save`] left.
pub fn remove(path: &Path) -> Result<()> {
    remove_tmp(path)?;
    remove_if_present(path)
}
