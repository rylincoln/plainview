//! Brings a case up to date: fingerprints, decodes and syncs its sources,
//! skipping whatever an earlier run has already done.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use crate::case::{
    io_error, now_rfc3339, remove_if_present, Case, LogEntry, PlaybackCopy, SourceFile, CASE_FILE,
};
use crate::correlate::{same_audio_overall, Recording, HOP_S};
use crate::drift::DriftStatus;
use crate::envelope::{envelope, loudness_strip};
use crate::fingerprint::sha256_file;
use crate::media::{decode_mono, probe, ChannelChoice, Probe, Tools};
use crate::playback::{make_copy, pick_encoder};
use crate::review::forget as forget_transcript;
use crate::sync::{group_tracks, solve, Placement, SyncInput, SyncQuality, SyncResult};
use crate::{wav, Error, Result, SR};

/// Audio with a lower overall RMS than this counts as no audio.
const SILENT_RMS: f64 = 1.0;

/// Decoded audio that falls short of its file by more than this, in seconds,
/// is logged.
const SHORT_AUDIO_S: f64 = 0.5;

/// A step of [`import_and_sync`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Fingerprint,
    Decode,
    Sync,
}

/// How far a stage has come. `done` and `total` are bytes of the source for
/// [`Stage::Fingerprint`]; the other stages go from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress<'a> {
    pub stage: Stage,
    /// The source being worked on; `None` for [`Stage::Sync`].
    pub source_id: Option<&'a str>,
    pub done: u64,
    pub total: u64,
}

/// Adds the videos in `add` to the case in `case_dir` and brings the case up
/// to date. The case is created, named after its folder, if there is none.
///
/// Videos already in the case are not added again, and no video is added if
/// any of `add` cannot be read or lies inside the case folder. Finished work is
/// saved as it is made, so calling this again with an empty `add` resumes an
/// interrupted run. When there is nothing to do, `progress` is not called and
/// nothing is written.
pub fn import_and_sync(
    case_dir: &Path,
    add: &[PathBuf],
    tools: &Tools,
    progress: &mut dyn FnMut(Progress),
) -> Result<Case> {
    import_and_sync_until(case_dir, add, tools, progress, &AtomicBool::new(false))
}

/// [`import_and_sync`], given up with [`Error::Cancelled`] once `cancel` is
/// set. It is looked at before each source is fingerprinted or decoded and
/// before the sync, so the step under way is finished first. What was done
/// stays, and a later call carries on from there.
pub fn import_and_sync_until(
    case_dir: &Path,
    add: &[PathBuf],
    tools: &Tools,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<Case> {
    let mut case = open_or_create(case_dir)?;
    add_sources(&mut case, case_dir, add, tools)?;
    if case.sources.is_empty() {
        return Err(Error::NoSources);
    }

    // What a stage finished before failing is logged too.
    let mut done = Vec::new();
    let outcome = fingerprint_sources(&mut case, case_dir, tools, progress, cancel, &mut done);
    log_stage(&mut case, case_dir, "fingerprint", &done)?;
    outcome?;

    let mut done = Vec::new();
    let outcome = decode_sources(&mut case, case_dir, tools, progress, cancel, &mut done);
    log_stage(&mut case, case_dir, "decode", &done)?;
    let envelopes = outcome?;

    if case.sync.is_none() {
        check(cancel)?;
        progress(sync_progress(0));
        case.sync = Some(sync_sources(&case, case_dir, &envelopes)?);
        let ids: Vec<String> = case.sources.iter().map(|s| s.id.clone()).collect();
        log_stage(&mut case, case_dir, "sync", &ids)?;
        progress(sync_progress(1));
    }
    Ok(case)
}

/// Takes a source out of the case in `case_dir` and deletes what was derived
/// from it. The video itself is left alone.
pub fn forget_source(case_dir: &Path, id: &str) -> Result<Case> {
    let mut case = Case::open(case_dir)?;
    if !case.remove_source(id) {
        return Err(Error::BadCase(format!("no source with id {id}")));
    }
    case.log.push(log_entry("source_removed", id.to_string()));
    // Saved first: a source still listed must not be left without its files.
    case.save(case_dir)?;
    remove_audio(case_dir, id)?;
    forget_transcript(case_dir, id)?;
    case.remove_playback(case_dir, id)?;
    Ok(case)
}

/// Points a source at `new_path`, for a video that has been moved or renamed.
/// A file with another fingerprint is refused with [`Error::BadCase`].
pub fn relocate_source(
    case_dir: &Path,
    id: &str,
    new_path: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Case> {
    let mut case = Case::open(case_dir)?;
    let Some(i) = case.sources.iter().position(|s| s.id == id) else {
        return Err(Error::BadCase(format!("no source with id {id}")));
    };
    let path = new_path.canonicalize().map_err(|e| io_error(new_path, e))?;
    let root = case_dir.canonicalize().map_err(|e| io_error(case_dir, e))?;
    if path.starts_with(&root) {
        return Err(Error::BadCase(format!(
            "a source video cannot be inside the case folder: {}",
            path.display()
        )));
    }
    if case.sources.iter().any(|s| s.id != id && s.path == path) {
        return Err(Error::BadCase(format!(
            "{} is already another video of this case",
            path.display()
        )));
    }
    let metadata = fs::metadata(&path).map_err(|e| io_error(&path, e))?;
    let sha256 = sha256_file(&path, progress)?;
    let source = &mut case.sources[i];
    if source.sha256.is_empty() || sha256 != source.sha256 {
        return Err(Error::BadCase(format!(
            "{} is not the same file as {}: its fingerprint differs",
            path.display(),
            source.file_name
        )));
    }
    let detail = format!("{id}: {} -> {}", source.path.display(), path.display());
    source.file_name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    source.path = path;
    source.size_bytes = metadata.len();
    source.modified_unix = modified_unix(&metadata);
    case.log.push(log_entry("source_relocated", detail));
    case.save(case_dir)?;
    Ok(case)
}

/// Makes a playback copy of a source for a window that cannot show the video
/// itself, or shows it too slowly, in place of any copy it had. The picture is
/// made no taller than `max_height` lines if that is given. `progress` goes
/// from 0 to 1. The source is only read.
pub fn make_playback_copy(
    case_dir: &Path,
    id: &str,
    tools: &Tools,
    max_height: Option<u32>,
    progress: &mut dyn FnMut(f64),
    cancel: &AtomicBool,
) -> Result<Case> {
    let mut case = Case::open(case_dir)?;
    let Some(source) = case.sources.iter().find(|s| s.id == id).cloned() else {
        return Err(Error::BadCase(format!("no source with id {id}")));
    };
    let encoder = pick_encoder(tools)?;
    let file_name = format!("{id}.{}", encoder.format);
    let dst = Case::playback_path(case_dir, &file_name);

    // The old copy is off the record before it is replaced.
    case.remove_playback(case_dir, id)?;
    case.save(case_dir)?;
    let length = source.duration_s.max(f64::MIN_POSITIVE);
    let mut report = |seconds: f64| progress((seconds / length).clamp(0.0, 1.0));
    make_copy(
        tools,
        encoder,
        &source.path,
        &dst,
        max_height,
        &mut report,
        cancel,
    )?;

    let made = probe(tools, &dst)?;
    let copy = PlaybackCopy {
        file_name,
        width: made.width,
        height: made.height,
        encoder: encoder.name.to_string(),
        made: now_rfc3339(),
    };
    let detail = format!("{id}: {}x{} {}", copy.width, copy.height, copy.encoder);
    case.set_playback_copy(id, copy)?;
    case.log.push(log_entry("playback_copy", detail));
    case.save(case_dir)?;
    Ok(case)
}

/// Deletes a source's playback copy, so that the source itself is shown.
pub fn drop_playback_copy(case_dir: &Path, id: &str) -> Result<Case> {
    let mut case = Case::open(case_dir)?;
    case.remove_playback(case_dir, id)?;
    case.save(case_dir)?;
    Ok(case)
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    Ok(())
}

fn sync_progress(done: u64) -> Progress<'static> {
    Progress {
        stage: Stage::Sync,
        source_id: None,
        done,
        total: 1,
    }
}

fn open_or_create(dir: &Path) -> Result<Case> {
    let file = dir.join(CASE_FILE);
    if file.try_exists().map_err(|e| io_error(&file, e))? {
        return Case::open(dir);
    }
    // Made absolute so that `.` has a name too.
    let full = std::path::absolute(dir).map_err(|e| io_error(dir, e))?;
    let name = full
        .file_name()
        .map_or("Case".into(), |name| name.to_string_lossy());
    Case::create(dir, &name)
}

/// Adds the videos that are not in the case yet: all of them, or none if any
/// cannot be read. One inside the case folder is refused, as it could be
/// mistaken for a derived file and deleted.
fn add_sources(case: &mut Case, dir: &Path, add: &[PathBuf], tools: &Tools) -> Result<()> {
    let case_dir = dir.canonicalize().map_err(|e| io_error(dir, e))?;
    let mut found: Vec<(PathBuf, Metadata, Probe)> = Vec::new();
    for path in add {
        let path = path.canonicalize().map_err(|e| io_error(path, e))?;
        if path.starts_with(&case_dir) {
            return Err(Error::BadCase(format!(
                "a source video cannot be inside the case folder: {}",
                path.display()
            )));
        }
        let known = case.sources.iter().any(|s| s.path == path);
        if known || found.iter().any(|(p, ..)| *p == path) {
            continue;
        }
        let metadata = fs::metadata(&path).map_err(|e| io_error(&path, e))?;
        let facts = probe(tools, &path)?;
        found.push((path, metadata, facts));
    }
    if found.is_empty() {
        return Ok(());
    }

    for (path, metadata, facts) in found {
        let id = case.new_source_id(&path);
        // A removed source may have had this id and left its audio behind.
        remove_audio(dir, &id)?;
        forget_transcript(dir, &id)?;
        case.remove_playback(dir, &id)?;
        case.sources.push(SourceFile {
            id,
            file_name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path,
            size_bytes: metadata.len(),
            modified_unix: modified_unix(&metadata),
            // Filled in by the fingerprint stage.
            sha256: String::new(),
            duration_s: facts.duration_s,
            width: facts.width,
            height: facts.height,
            has_audio: facts.has_audio,
            channel: ChannelChoice::Mixed,
        });
    }
    case.sync = None;
    case.save(dir)
}

/// Fingerprints every source that is new or looks different on disk. One whose
/// content has changed loses its audio, and the case its sync.
fn fingerprint_sources(
    case: &mut Case,
    dir: &Path,
    tools: &Tools,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
    done: &mut Vec<String>,
) -> Result<()> {
    for i in 0..case.sources.len() {
        let old = &case.sources[i];
        // Read before hashing: a later write then shows up on the next run.
        let metadata = fs::metadata(&old.path).map_err(|e| io_error(&old.path, e))?;
        let (size_bytes, modified_unix) = (metadata.len(), modified_unix(&metadata));
        let looks_same = old.size_bytes == size_bytes && old.modified_unix == modified_unix;
        if looks_same && !old.sha256.is_empty() {
            continue;
        }
        check(cancel)?;

        let sha256 = sha256_file(&old.path, &mut |done, total| {
            progress(Progress {
                stage: Stage::Fingerprint,
                source_id: Some(&old.id),
                done,
                total,
            });
        })?;
        let mut new = SourceFile {
            size_bytes,
            modified_unix,
            sha256,
            ..old.clone()
        };
        // A new source was probed as it was added, so it needs this only if it
        // has been written to since.
        if new.sha256 != old.sha256 && !looks_same {
            let facts = probe(tools, &old.path)?;
            new.duration_s = facts.duration_s;
            new.width = facts.width;
            new.height = facts.height;
            new.has_audio = facts.has_audio;
            new.channel = ChannelChoice::Mixed;
            // Gone before the new fingerprint is saved, so that the two can
            // never be taken to belong together.
            remove_audio(dir, &old.id)?;
            forget_transcript(dir, &old.id)?;
            let id = old.id.clone();
            case.remove_playback(dir, &id)?;
            let old = &case.sources[i];
            if !old.sha256.is_empty() {
                let detail = format!("{}: sha256 {} -> {}", old.id, old.sha256, new.sha256);
                case.log.push(log_entry("source_changed", detail));
            }
            case.sync = None;
        }
        done.push(new.id.clone());
        case.sources[i] = new;
        case.save(dir)?;
    }
    Ok(())
}

/// Decodes every source that has audio but none on disk. Returns the
/// envelope of each source if the case is to be synced, and nothing otherwise.
fn decode_sources(
    case: &mut Case,
    dir: &Path,
    tools: &Tools,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
    done: &mut Vec<String>,
) -> Result<Vec<Vec<f32>>> {
    let syncing = case.sync.is_none();
    let mut envelopes = Vec::new();
    for i in 0..case.sources.len() {
        let id = case.sources[i].id.clone();
        let path = Case::audio_path(dir, &id);
        let samples = if !case.sources[i].has_audio {
            Vec::new()
        } else if !path.try_exists().map_err(|e| io_error(&path, e))? {
            check(cancel)?;
            let mut report = |done| {
                progress(Progress {
                    stage: Stage::Decode,
                    source_id: Some(&id),
                    done,
                    total: 1,
                });
            };
            report(0);
            remove_audio(dir, &id)?;
            let decoded = decode_mono(tools, &case.sources[i].path)?;
            // Saved first: once the audio exists it is not decoded again.
            case.sources[i].channel = decoded.channel;
            let audio_s = decoded.samples.len() as f64 / f64::from(SR);
            let file_s = case.sources[i].duration_s;
            if file_s - audio_s > SHORT_AUDIO_S {
                let detail = format!("{id}: {audio_s:.2} s of audio in a {file_s:.2} s file");
                case.log.push(log_entry("audio_short", detail));
            }
            case.save(dir)?;
            wav::write(&path, &decoded.samples)?;
            done.push(id.clone());
            report(1);
            decoded.samples
        } else if syncing {
            wav::read(&path)?
        } else {
            Vec::new()
        };
        if syncing {
            envelopes.push(audible_envelope(&samples));
        }
    }
    Ok(envelopes)
}

/// The envelope of `samples`, or an empty one if they are silent.
fn audible_envelope(samples: &[i16]) -> Vec<f32> {
    let energy: f64 = samples.iter().map(|&s| f64::from(s).powi(2)).sum();
    if energy < SILENT_RMS.powi(2) * samples.len() as f64 {
        return Vec::new();
    }
    envelope(samples)
}

/// Places the sources by their `envelopes`, which are in the same order.
fn sync_sources(case: &Case, dir: &Path, envelopes: &[Vec<f32>]) -> Result<SyncResult> {
    let inputs: Vec<SyncInput> = case
        .sources
        .iter()
        .zip(envelopes)
        .map(|(s, envelope)| SyncInput {
            id: &s.id,
            envelope,
            duration_s: s.duration_s,
        })
        .collect();
    let reference = inputs
        .iter()
        .find(|i| !i.envelope.is_empty())
        .unwrap_or(&inputs[0]);
    let mut placements = solve(&inputs);
    apply_manual_offsets(&mut placements, &case.manual_offsets);

    // The callbacks cannot return an error, so it is kept for afterwards.
    let failure = RefCell::new(None);
    let same = |a: &str, b: &str, lag_hops: i64| {
        compare_audio(dir, a, b, lag_hops).unwrap_or_else(|e| {
            failure.replace(Some(e));
            0.0
        })
    };
    let audio_hops = |id: &str| {
        let input = inputs.iter().find(|i| i.id == id);
        input.map_or(0, |i| i.envelope.len())
    };
    let loudness = |id: &str| {
        // A source placed by hand need not have any audio.
        if audio_hops(id) == 0 {
            return String::new();
        }
        match wav::read(&Case::audio_path(dir, id)) {
            Ok(samples) => loudness_strip(&samples),
            Err(e) => {
                failure.replace(Some(e));
                String::new()
            }
        }
    };
    let tracks = group_tracks(&mut placements, &same, &loudness, &|id| {
        // Not the video's duration: its audio may end sooner.
        audio_hops(id) as f64 * HOP_S
    });
    if let Some(e) = failure.into_inner() {
        return Err(e);
    }

    Ok(SyncResult {
        reference_id: reference.id.to_string(),
        placements,
        tracks,
    })
}

/// [`same_audio_overall`] of the derived audio of two sources, which is read
/// only as far as it is being compared.
fn compare_audio(dir: &Path, a: &str, b: &str, lag_hops: i64) -> Result<f64> {
    let (path_a, path_b) = (Case::audio_path(dir, a), Case::audio_path(dir, b));
    same_audio_overall(
        &Recording {
            len: wav::sample_count(&path_a)?,
            read: &|start, len| wav::read_range(&path_a, start, len),
        },
        &Recording {
            len: wav::sample_count(&path_b)?,
            read: &|start, len| wav::read_range(&path_b, start, len),
        },
        lag_hops,
    )
}

/// Moves the hand-placed sources, then starts the timeline at the earliest
/// placement again. Sources with neither audio nor a manual offset are not
/// really placed: they have no say in this and stay at 0. The first source is
/// the exception once any offset is set by hand, as it is what those count from.
fn apply_manual_offsets(placements: &mut [Placement], manual: &BTreeMap<String, f64>) {
    // The first source comes first, so that the others follow it if it has
    // been moved from where it was solved to be.
    let mut first_start = placements[0].offset_s;
    for (i, p) in placements.iter_mut().enumerate() {
        let Some(offset_s) = manual.get(&p.source_id) else {
            continue;
        };
        p.offset_s = first_start + offset_s;
        p.rate = 1.0;
        p.synced_via = None;
        p.confidence_z = None;
        p.quality = SyncQuality::Manual;
        // These describe the link that no longer holds.
        p.drift.clear();
        p.drift_status = DriftStatus::TooShort;
        if i == 0 {
            first_start = p.offset_s;
        }
    }

    let any_manual = placements.iter().any(|p| p.quality == SyncQuality::Manual);
    let mut placed: Vec<&mut Placement> = placements
        .iter_mut()
        .enumerate()
        .filter(|(i, p)| p.quality != SyncQuality::NoAudio || (*i == 0 && any_manual))
        .map(|(_, p)| p)
        .collect();
    let earliest = placed
        .iter()
        .map(|p| p.offset_s)
        .fold(f64::INFINITY, f64::min);
    for p in &mut placed {
        p.offset_s -= earliest;
    }
}

/// Deletes a source's derived audio, finished or not.
fn remove_audio(dir: &Path, id: &str) -> Result<()> {
    let path = Case::audio_path(dir, id);
    remove_if_present(&wav::part_path(&path))?;
    remove_if_present(&path)
}

/// Logs and saves what a stage did; nothing if it had no work.
fn log_stage(case: &mut Case, dir: &Path, action: &str, ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    case.log.push(log_entry(action, ids.join(", ")));
    case.save(dir)
}

fn log_entry(action: &str, detail: String) -> LogEntry {
    LogEntry {
        at: now_rfc3339(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        action: action.to_string(),
        detail,
    }
}

/// Modification time in whole seconds since the epoch; 0 where the platform
/// has none.
fn modified_unix(metadata: &Metadata) -> i64 {
    let Ok(modified) = metadata.modified() else {
        return 0;
    };
    match modified.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs() as i64,
        Err(before) => -(before.duration().as_secs() as i64),
    }
}
