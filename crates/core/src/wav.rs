//! Reads and writes the derived audio: 16-bit mono WAV at [`SR`].

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

use crate::case::{create_fresh, io_error};
use crate::{Error, Result, SR};

const SPEC: WavSpec = WavSpec {
    channels: 1,
    sample_rate: SR,
    bits_per_sample: 16,
    sample_format: SampleFormat::Int,
};

/// Writes `samples` to `path`, creating its folder if needed.
///
/// The audio goes to `<path>.part` first, so that `path` is never incomplete.
pub fn write(path: &Path, samples: &[i16]) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
    }
    let part = part_path(path);

    let file = create_fresh(&part)?;
    let mut buffered = BufWriter::new(file);
    let mut writer = WavWriter::new(&mut buffered, SPEC).map_err(|e| wav_error(&part, e))?;
    for &sample in samples {
        writer
            .write_sample(sample)
            .map_err(|e| wav_error(&part, e))?;
    }
    writer.finalize().map_err(|e| wav_error(&part, e))?;
    buffered.flush().map_err(|e| io_error(&part, e))?;
    buffered
        .get_ref()
        .sync_all()
        .map_err(|e| io_error(&part, e))?;
    // Windows cannot rename a file that is still open.
    drop(buffered);

    fs::rename(&part, path).map_err(|e| io_error(path, e))
}

/// Where [`write`] keeps the audio for `path` until it is complete.
pub(crate) fn part_path(path: &Path) -> PathBuf {
    let mut part = OsString::from(path);
    part.push(".part");
    PathBuf::from(part)
}

/// Reads a file written by [`write`]. Any other format is [`Error::BadCase`].
pub fn read(path: &Path) -> Result<Vec<i16>> {
    read_range(path, 0, usize::MAX)
}

/// Reads up to `len` samples from `start_sample` on, as [`read`]; fewer if the
/// file ends before that. Only these are held in memory.
pub fn read_range(path: &Path, start_sample: usize, len: usize) -> Result<Vec<i16>> {
    let mut reader = open(path)?;
    let start = reader
        .duration()
        .min(u32::try_from(start_sample).unwrap_or(u32::MAX));
    reader.seek(start).map_err(|e| io_error(path, e))?;
    reader
        .samples::<i16>()
        .take(len)
        .collect::<hound::Result<Vec<i16>>>()
        .map_err(|e| wav_error(path, e))
}

/// Number of samples in a file that [`read`] accepts.
pub fn sample_count(path: &Path) -> Result<usize> {
    Ok(open(path)?.duration() as usize)
}

fn open(path: &Path) -> Result<WavReader<BufReader<File>>> {
    let file = File::open(path).map_err(|e| io_error(path, e))?;
    let reader = WavReader::new(BufReader::new(file)).map_err(|e| wav_error(path, e))?;
    let spec = reader.spec();
    if spec != SPEC {
        let kind = match spec.sample_format {
            SampleFormat::Int => "PCM",
            SampleFormat::Float => "float",
        };
        return Err(Error::BadCase(format!(
            "{}: expected {SR} Hz, 1 channel, 16-bit PCM, found {} Hz, {} channel(s), {}-bit {kind}",
            path.display(),
            spec.sample_rate,
            spec.channels,
            spec.bits_per_sample,
        )));
    }
    Ok(reader)
}

fn wav_error(path: &Path, error: hound::Error) -> Error {
    match error {
        hound::Error::IoError(source) => io_error(path, source),
        other => Error::BadCase(format!("{}: {other}", path.display())),
    }
}
