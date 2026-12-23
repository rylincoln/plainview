//! The speech models: which there are, whether they are on this computer, and
//! fetching one. Nothing else in the app or the core uses the network, and
//! this does so only when the user asks for a model.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use plainview_core::fingerprint::sha256_file;
use serde::Serialize;
use ureq::tls::{TlsConfig, TlsProvider};
use ureq::Agent;

/// The models come from the whisper.cpp project's files, at one fixed
/// revision, so that what is fetched cannot change under the checksums below.
const SOURCE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1";

/// A connection that sends nothing for this long is given up.
const STALLED: Duration = Duration::from_secs(60);

/// A speech model that can be fetched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Model {
    /// What the app calls it.
    pub id: &'static str,
    pub file: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
}

pub const MODELS: [Model; 2] = [
    Model {
        id: "best",
        file: "ggml-large-v3-turbo-q5_0.bin",
        size_bytes: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    },
    Model {
        id: "fast",
        file: "ggml-small-q5_1.bin",
        size_bytes: 190_085_487,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    },
];

/// A model as the window sees it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModelView {
    pub id: &'static str,
    pub size_bytes: u64,
    /// Whether it is on this computer, whole and checked.
    pub present: bool,
    /// Whether it is the one to suggest for this computer.
    pub recommended: bool,
}

impl Model {
    pub fn find(id: &str) -> Option<Model> {
        MODELS.into_iter().find(|m| m.id == id)
    }

    pub fn url(&self) -> String {
        format!("{SOURCE}/{}", self.file)
    }

    /// Where the model is kept under the app's own folder `dir`. A file is
    /// only ever put here once its checksum has been found right.
    pub fn path(&self, dir: &Path) -> PathBuf {
        folder(dir).join(self.file)
    }
}

fn folder(dir: &Path) -> PathBuf {
    dir.join("models")
}

/// The id of the model to suggest: the best one where the graphics processor
/// does the work or there are many cores, otherwise the fast one.
pub fn recommended() -> &'static str {
    let apple_silicon = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if apple_silicon || cores >= 12 {
        "best"
    } else {
        "fast"
    }
}

pub fn list(dir: &Path) -> Vec<ModelView> {
    MODELS
        .iter()
        .map(|m| ModelView {
            id: m.id,
            size_bytes: m.size_bytes,
            present: m.path(dir).is_file(),
            recommended: m.id == recommended(),
        })
        .collect()
}

/// Fetches `model` into the app's folder `dir`, calling `progress` with the
/// bytes had so far. What an earlier, broken attempt fetched is kept and added
/// to. A file whose checksum is wrong is deleted and reported. Setting
/// `cancel` stops it, keeping what it has.
pub fn download(
    model: Model,
    dir: &Path,
    progress: &mut dyn FnMut(u64),
    cancel: &AtomicBool,
) -> Result<(), String> {
    fetch(
        &model.url(),
        &model.path(dir),
        model.size_bytes,
        model.sha256,
        progress,
        cancel,
    )
}

/// [`download`], from any address to any place.
pub fn fetch(
    url: &str,
    dst: &Path,
    size_bytes: u64,
    sha256: &str,
    progress: &mut dyn FnMut(u64),
    cancel: &AtomicBool,
) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(text)?;
    }
    let part = {
        let mut name = dst.as_os_str().to_owned();
        name.push(".part");
        PathBuf::from(name)
    };
    let mut have = fs::metadata(&part).map_or(0, |m| m.len());
    // More than the whole file cannot be the start of it.
    if have > size_bytes {
        fs::remove_file(&part).map_err(text)?;
        have = 0;
    }

    if have < size_bytes {
        let config = Agent::config_builder()
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::NativeTls)
                    .build(),
            )
            .timeout_per_read(Some(STALLED))
            .timeout_connect(Some(STALLED))
            .http_status_as_error(false)
            .build();
        let agent: Agent = config.into();
        let mut request = agent.get(url);
        if have > 0 {
            request = request.header("Range", format!("bytes={have}-"));
        }
        let mut response = request
            .call()
            .map_err(|e| format!("Could not reach the download: {e}"))?;
        let mut file = match response.status().as_u16() {
            206 if have > 0 => File::options().append(true).open(&part).map_err(text)?,
            // The whole file, whether or not a part was asked for.
            200 => {
                have = 0;
                File::create(&part).map_err(text)?
            }
            status => return Err(format!("The download answered with status {status}.")),
        };
        progress(have);
        let mut reader = response.body_mut().as_reader();
        let mut buffer = vec![0u8; 1 << 16];
        while have < size_bytes {
            if cancel.load(Ordering::Relaxed) {
                return Err("The download was stopped.".to_string());
            }
            let n = reader
                .read(&mut buffer)
                .map_err(|e| format!("The download broke off: {e}"))?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n]).map_err(text)?;
            have += n as u64;
            progress(have.min(size_bytes));
        }
        file.sync_all().map_err(text)?;
    }

    let found = if fs::metadata(&part).map_or(0, |m| m.len()) == size_bytes {
        sha256_file(&part, &mut |_, _| {}).map_err(|e| e.to_string())?
    } else {
        String::new()
    };
    if found != sha256 {
        if have >= size_bytes {
            // Not the file that was promised: none of it can be used.
            fs::remove_file(&part).map_err(text)?;
            return Err("The downloaded file is not the one expected, so it was deleted.".into());
        }
        return Err("The download ended early. Start it again to carry on.".into());
    }
    // Windows will not rename over a file that is there.
    let _ = fs::remove_file(dst);
    fs::rename(&part, dst).map_err(text)
}
