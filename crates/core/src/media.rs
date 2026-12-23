//! Finds ffmpeg/ffprobe and uses them to inspect and decode source videos.
//! Sources are only ever read.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::{Error, Result, SR};

/// Level difference beyond which the quieter stereo channel counts as silent.
const DEAD_CHANNEL_DB: f64 = 20.0;

/// Only every n-th stereo frame is used to measure channel levels.
const RMS_STRIDE: usize = 7;

/// Filter that puts silence where the audio's timestamps leave a gap, whether
/// before it starts or inside it. Without it, everything after a gap would sit
/// too early, since a sample's index is taken as its time in the file.
const KEEP_TIMESTAMPS: &str = "aresample=async=1:first_pts=0";

/// Paths of the external programs.
#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Tools {
    /// Looks for each program in `dir` first, then on `PATH`.
    pub fn locate(dir: Option<&Path>) -> Result<Tools> {
        Self::locate_in(&dir.map(Path::to_path_buf).into_iter().collect::<Vec<_>>())
    }

    /// Looks for each program in each of `dirs` in turn, then on `PATH`. The
    /// two need not be found in the same place.
    pub fn locate_in(dirs: &[PathBuf]) -> Result<Tools> {
        Ok(Tools {
            ffmpeg: find_program("ffmpeg", dirs)?,
            ffprobe: find_program("ffprobe", dirs)?,
        })
    }
}

fn find_program(name: &'static str, dirs: &[PathBuf]) -> Result<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    dirs.iter()
        .cloned()
        .chain(std::env::split_paths(&path_var))
        // An empty entry would mean "the current directory".
        .filter(|d| !d.as_os_str().is_empty())
        .map(|d| d.join(&file))
        .find(|p| p.is_file())
        .ok_or(Error::ToolMissing(name))
}

/// Basic facts about a video file.
#[derive(Debug, Clone, PartialEq)]
pub struct Probe {
    pub duration_s: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
}

#[derive(Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    streams: Vec<FfprobeStream>,
    format: FfprobeFormat,
}

#[derive(Deserialize)]
struct FfprobeStream {
    codec_type: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Deserialize)]
struct FfprobeFormat {
    duration: Option<String>,
}

/// Reads duration, frame size and audio presence with ffprobe.
pub fn probe(tools: &Tools, path: &Path) -> Result<Probe> {
    let mut cmd = Command::new(&tools.ffprobe);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration:stream=codec_type,width,height",
        "-of",
        "json",
        "-i",
    ])
    .arg(input_arg(path));
    let stdout = run("ffprobe", cmd, path)?;

    let failed = |detail: String| Error::ToolFailed {
        tool: "ffprobe",
        detail: format!("{}: {detail}", path.display()),
    };
    let out: FfprobeOutput =
        serde_json::from_slice(&stdout).map_err(|e| failed(format!("unreadable output: {e}")))?;
    let duration_s = out
        .format
        .duration
        .and_then(|d| d.parse().ok())
        .ok_or_else(|| failed("no duration reported".to_string()))?;
    let is = |s: &FfprobeStream, kind: &str| s.codec_type.as_deref() == Some(kind);
    let video = out.streams.iter().find(|s| is(s, "video"));

    Ok(Probe {
        duration_s,
        width: video.and_then(|s| s.width).unwrap_or(0),
        height: video.and_then(|s| s.height).unwrap_or(0),
        has_audio: out.streams.iter().any(|s| is(s, "audio")),
    })
}

/// How the stereo source was reduced to mono.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelChoice {
    /// Both channels averaged.
    Mixed,
    /// Right channel was silent.
    LeftOnly,
    /// Left channel was silent.
    RightOnly,
}

/// Mono audio at [`SR`].
#[derive(Debug, Clone)]
pub struct Decoded {
    pub samples: Vec<i16>,
    pub channel: ChannelChoice,
}

/// Decodes a file's audio to mono at [`SR`], so that sample `n` is heard
/// `n / SR` seconds into the file. If one stereo channel is silent, only the
/// live one is kept. A file without audio yields no samples.
pub fn decode_mono(tools: &Tools, path: &Path) -> Result<Decoded> {
    if !probe(tools, path)?.has_audio {
        return Ok(Decoded {
            samples: Vec::new(),
            channel: ChannelChoice::Mixed,
        });
    }
    let mut cmd = Command::new(&tools.ffmpeg);
    cmd.args(["-v", "error", "-i"])
        .arg(input_arg(path))
        .args(["-vn", "-af", KEEP_TIMESTAMPS, "-ac", "2", "-ar"])
        .arg(SR.to_string())
        .args(["-f", "s16le", "-"]);
    let raw = run("ffmpeg", cmd, path)?;
    Ok(downmix(&raw))
}

/// Marks `path` as a local file, so that a name such as `take:1.mp4` or a URL
/// is never treated as a protocol.
pub(crate) fn input_arg(path: &Path) -> OsString {
    let mut arg = OsString::from("file:");
    arg.push(path);
    arg
}

/// Runs a tool on `input` and returns its standard output.
fn run(tool: &'static str, mut cmd: Command, input: &Path) -> Result<Vec<u8>> {
    let out = cmd.output().map_err(|source| Error::Io {
        path: PathBuf::from(cmd.get_program()),
        source,
    })?;
    if !out.status.success() {
        return Err(Error::ToolFailed {
            tool,
            detail: format!(
                "{} ({}): {}",
                input.display(),
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        });
    }
    Ok(out.stdout)
}

/// Reduces interleaved little-endian 16-bit stereo to mono.
fn downmix(raw: &[u8]) -> Decoded {
    let frames = raw.as_chunks::<4>().0.iter().map(|f| {
        (
            i16::from_le_bytes([f[0], f[1]]),
            i16::from_le_bytes([f[2], f[3]]),
        )
    });

    let (mut sum_l, mut sum_r, mut count) = (0.0_f64, 0.0_f64, 0_u64);
    for (l, r) in frames.clone().step_by(RMS_STRIDE) {
        sum_l += f64::from(l) * f64::from(l);
        sum_r += f64::from(r) * f64::from(r);
        count += 1;
    }
    let rms = |sum: f64| (sum / count.max(1) as f64).sqrt() + 1e-9;
    let ratio_db = 20.0 * (rms(sum_l) / rms(sum_r)).log10();

    let channel = if ratio_db > DEAD_CHANNEL_DB {
        ChannelChoice::LeftOnly
    } else if ratio_db < -DEAD_CHANNEL_DB {
        ChannelChoice::RightOnly
    } else {
        ChannelChoice::Mixed
    };
    let samples = frames
        .map(|(l, r)| match channel {
            ChannelChoice::LeftOnly => l,
            ChannelChoice::RightOnly => r,
            // Floor division; the average of two i16 values always fits.
            ChannelChoice::Mixed => (i32::from(l) + i32::from(r)).div_euclid(2) as i16,
        })
        .collect();

    Decoded { samples, channel }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo(frames: &[(i16, i16)]) -> Vec<u8> {
        frames
            .iter()
            .flat_map(|&(l, r)| [l.to_le_bytes(), r.to_le_bytes()].concat())
            .collect()
    }

    #[test]
    fn downmix_averages_with_floor_division() {
        // The first frame is the only one measured, so it sets both levels.
        let frames = [(100, 100), (-3, 0), (3, 0), (i16::MIN, i16::MIN)];
        let d = downmix(&stereo(&frames));
        assert_eq!(d.channel, ChannelChoice::Mixed);
        assert_eq!(d.samples, [100, -2, 1, i16::MIN]);
    }

    #[test]
    fn downmix_drops_a_channel_only_beyond_20_db() {
        let quieter = downmix(&stereo(&[(1000, 101)]));
        assert_eq!(quieter.channel, ChannelChoice::Mixed);
        let silent = downmix(&stereo(&[(1000, 99)]));
        assert_eq!(silent.channel, ChannelChoice::LeftOnly);
        assert_eq!(silent.samples, [1000]);
    }

    #[test]
    fn downmix_of_nothing_is_empty() {
        let d = downmix(&[]);
        assert_eq!(d.channel, ChannelChoice::Mixed);
        assert!(d.samples.is_empty());
    }

    #[test]
    fn channel_choice_serializes_as_snake_case() {
        let json = serde_json::to_string(&ChannelChoice::RightOnly).unwrap();
        assert_eq!(json, "\"right_only\"");
    }
}
