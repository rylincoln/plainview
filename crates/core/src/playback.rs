//! Makes videos the app's window can show: a playback copy of a source the
//! window cannot play itself, and generated clips for the playback self-test.
//! A copy is only ever shown; the source stays the file of record.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::case::{create_fresh, io_error, remove_if_present};
use crate::media::{input_arg, Tools};
use crate::{Error, Result};

/// A way of encoding video that the system's web view can be expected to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoder {
    /// ffmpeg's name for the video encoder.
    pub name: &'static str,
    /// ffmpeg's name for the audio encoder used with it.
    pub audio: &'static str,
    /// Container format, which is also the file extension.
    pub format: &'static str,
    /// Whether quality is set by a bit rate, as hardware encoders need.
    by_bit_rate: bool,
    extra: &'static [&'static str],
}

const VIDEOTOOLBOX: Encoder = Encoder {
    name: "h264_videotoolbox",
    audio: "aac",
    format: "mp4",
    by_bit_rate: true,
    // A Mac with no hardware encoder to offer, such as a virtual one, then
    // uses the system's software encoder; the others still use hardware.
    extra: &["-allow_sw", "1"],
};
const MEDIA_FOUNDATION: Encoder = Encoder {
    name: "h264_mf",
    audio: "aac",
    format: "mp4",
    by_bit_rate: true,
    extra: &[],
};
const X264: Encoder = Encoder {
    name: "libx264",
    audio: "aac",
    format: "mp4",
    by_bit_rate: false,
    extra: &["-preset", "veryfast", "-crf", "23"],
};
const OPENH264: Encoder = Encoder {
    name: "libopenh264",
    audio: "aac",
    format: "mp4",
    by_bit_rate: true,
    extra: &[],
};
const VP8: Encoder = Encoder {
    name: "libvpx",
    audio: "libvorbis",
    format: "webm",
    by_bit_rate: true,
    extra: &["-deadline", "realtime", "-cpu-used", "8"],
};

/// The encoders to try on this system, best first. Each system's own H.264
/// encoder leads where there is one, since its web view is sure to play that.
/// On Linux the web view plays through GStreamer, where VP8 needs no extra
/// codec package and H.264 often does.
fn preferred() -> &'static [Encoder] {
    if cfg!(target_os = "macos") {
        &[VIDEOTOOLBOX, X264, OPENH264]
    } else if cfg!(target_os = "windows") {
        &[MEDIA_FOUNDATION, X264, OPENH264]
    } else {
        &[VP8, X264, OPENH264]
    }
}

/// Whether `listing`, the output of `ffmpeg -encoders`, has the encoder and
/// its audio encoder.
fn lists(listing: &str, encoder: &Encoder) -> bool {
    let has = |name: &str| {
        listing
            .lines()
            .any(|line| line.split_whitespace().nth(1) == Some(name))
    };
    has(encoder.name) && has(encoder.audio)
}

/// The best encoder in `listing`.
#[cfg(test)]
fn pick_from(listing: &str) -> Option<Encoder> {
    preferred().iter().copied().find(|e| lists(listing, e))
}

/// Chooses the encoder for playback copies with the ffmpeg at hand: the best
/// one it lists that also manages to encode a few frames. A system encoder
/// can be listed and still not work, for want of hardware or a system part.
pub fn pick_encoder(tools: &Tools) -> Result<Encoder> {
    let mut cmd = Command::new(&tools.ffmpeg);
    cmd.args(["-hide_banner", "-encoders"]);
    let out = cmd.output().map_err(|e| io_error(&tools.ffmpeg, e))?;
    let listing = String::from_utf8_lossy(&out.stdout);
    preferred()
        .iter()
        .copied()
        .filter(|e| lists(&listing, e))
        .find(|e| works(tools, e))
        .ok_or(Error::ToolFailed {
            tool: "ffmpeg",
            detail: "it has no video encoder this app can use for playback copies".to_string(),
        })
}

/// Whether the encoder can encode a few small frames to nowhere.
fn works(tools: &Tools, encoder: &Encoder) -> bool {
    let mut cmd = Command::new(&tools.ffmpeg);
    cmd.args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=320x240:rate=30:duration=0.5")
        .args([
            "-f",
            "lavfi",
            "-i",
            "anullsrc=sample_rate=48000",
            "-shortest",
        ]);
    encoder.codec_args(&mut cmd, 240);
    cmd.args(["-f", "null", "-"]).stdin(Stdio::null());
    cmd.output().is_ok_and(|out| out.status.success())
}

/// Bits per second for a picture `height` lines tall.
fn bit_rate(height: u32) -> &'static str {
    match height {
        0..=480 => "2M",
        481..=720 => "4M",
        _ => "6M",
    }
}

impl Encoder {
    /// The codecs, with a keyframe every second so that jumps land quickly.
    fn codec_args(&self, cmd: &mut Command, height: u32) {
        cmd.args(["-c:v", self.name, "-pix_fmt", "yuv420p"]);
        cmd.args(self.extra);
        if self.by_bit_rate {
            cmd.args(["-b:v", bit_rate(height)]);
        }
        cmd.args(["-force_key_frames", "expr:gte(t,n_forced)"]);
        cmd.args(["-c:a", self.audio, "-b:a", "128k", "-ac", "2"]);
    }

    /// The output half of an ffmpeg command: codecs and container.
    fn output_args(&self, cmd: &mut Command, height: u32) {
        self.codec_args(cmd, height);
        if self.format == "mp4" {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.args(["-f", self.format]);
    }
}

/// Where a file is written until it is whole.
fn part_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    path.with_file_name(name)
}

/// Runs an ffmpeg command that writes `dst`, which appears only once it is
/// whole. `progress` gets the seconds of output written so far. Setting
/// `cancel` stops ffmpeg and gives [`Error::Cancelled`].
fn encode(
    mut cmd: Command,
    dst: &Path,
    progress: &mut dyn FnMut(f64),
    cancel: &AtomicBool,
) -> Result<()> {
    if let Some(folder) = dst.parent() {
        std::fs::create_dir_all(folder).map_err(|e| io_error(folder, e))?;
    }
    let part = part_path(dst);
    // Made here so that a symlink left at that name is not written through.
    drop(create_fresh(&part)?);
    cmd.args(["-progress", "pipe:1", "-y"])
        .arg(input_arg(&part))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let program = PathBuf::from(cmd.get_program());
    let mut child = cmd.spawn().map_err(|e| io_error(&program, e))?;

    let outcome = watch(&mut child, progress, cancel);
    let outcome = outcome.and_then(|()| std::fs::rename(&part, dst).map_err(|e| io_error(dst, e)));
    if outcome.is_err() {
        remove_if_present(&part)?;
    }
    outcome
}

/// Follows a running ffmpeg to its end.
fn watch(child: &mut Child, progress: &mut dyn FnMut(f64), cancel: &AtomicBool) -> Result<()> {
    // Errors are read on another thread: a full pipe would stall ffmpeg.
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let stdout = child.stdout.take().expect("stdout is piped");
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Cancelled);
        }
        // Despite its name, `out_time_ms` is in microseconds too.
        let micros = line
            .strip_prefix("out_time_us=")
            .and_then(|v| v.trim().parse::<f64>().ok());
        if let Some(micros) = micros {
            progress(micros.max(0.0) / 1e6);
        }
    }
    let status = child.wait().map_err(|e| io_error(Path::new("ffmpeg"), e))?;
    let errors = errors.join().unwrap_or_default();
    if !status.success() {
        return Err(Error::ToolFailed {
            tool: "ffmpeg",
            detail: format!("({status}): {}", errors.trim()),
        });
    }
    Ok(())
}

/// Writes a copy of the video `src` to `dst` that the window can play: its
/// first picture and first sound stream, the picture no taller than
/// `max_height` lines if that is given. `src` is only read.
pub fn make_copy(
    tools: &Tools,
    encoder: Encoder,
    src: &Path,
    dst: &Path,
    max_height: Option<u32>,
    progress: &mut dyn FnMut(f64),
    cancel: &AtomicBool,
) -> Result<()> {
    let mut cmd = Command::new(&tools.ffmpeg);
    cmd.args(["-v", "error", "-nostdin", "-i"])
        .arg(input_arg(src))
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn"]);
    // Encoders want even sizes; -2 keeps the shape and rounds to one.
    let height = max_height.unwrap_or(u32::MAX);
    cmd.arg("-vf").arg(match max_height {
        Some(h) => {
            format!("scale=-2:'min(ih,{h})':flags=bilinear,scale=trunc(iw/2)*2:trunc(ih/2)*2")
        }
        None => "scale=trunc(iw/2)*2:trunc(ih/2)*2".to_string(),
    });
    encoder.output_args(&mut cmd, height);
    encode(cmd, dst, progress, cancel)
}

/// One generated clip for the playback self-test: a moving test picture with
/// a running clock, and a pattern of tones.
#[derive(Clone, Copy, Debug)]
pub struct TestClip {
    pub width: u32,
    pub height: u32,
    pub seconds: f64,
    /// Where in the common pattern the clip starts, so that clips with
    /// different starts line up like cameras that began at different times.
    pub start_s: f64,
}

/// Writes a generated test clip to `dst`. No file is read.
pub fn make_test_clip(tools: &Tools, encoder: Encoder, clip: TestClip, dst: &Path) -> Result<()> {
    let TestClip {
        width,
        height,
        seconds,
        start_s,
    } = clip;
    let end = start_s + seconds;
    let picture = format!(
        "testsrc2=size={width}x{height}:rate=30:duration={end},trim=start={start_s},setpts=PTS-STARTPTS"
    );
    // A short tone each second, its pitch stepping through an eight-second cycle.
    let sound = format!(
        "aevalsrc='0.3*sin(2*PI*(300+100*floor(mod(t+{start_s},8)))*t)*lt(mod(t+{start_s},1),0.25)':sample_rate=48000:duration={seconds}"
    );
    let mut cmd = Command::new(&tools.ffmpeg);
    cmd.args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", &picture])
        .args(["-f", "lavfi", "-i", &sound, "-shortest"]);
    encoder.output_args(&mut cmd, height);
    encode(cmd, dst, &mut |_| {}, &AtomicBool::new(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTING: &str = "Encoders:
 V..... = Video
 ------
 V....D libx264              libx264 H.264
 V....D h264_videotoolbox    VideoToolbox H.264 Encoder (codec h264)
 V....D h264_mf              H264 via MediaFoundation (codec h264)
 V....D libvpx               libvpx VP8 (codec vp8)
 A....D aac                  AAC (Advanced Audio Coding)
 A....D libvorbis            libvorbis (codec vorbis)
";

    #[test]
    fn the_systems_own_encoder_is_preferred() {
        let picked = pick_from(LISTING).unwrap();
        assert_eq!(picked, preferred()[0]);
    }

    #[test]
    fn falls_back_when_the_first_choice_is_missing() {
        let first = preferred()[0].name;
        let listing: String = LISTING
            .lines()
            .filter(|l| !l.contains(first))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(pick_from(&listing).unwrap().name, "libx264");
    }

    #[test]
    fn an_encoder_needs_its_audio_encoder_too() {
        assert_eq!(pick_from(" V....D libx264   x\n"), None);
        assert_eq!(pick_from(""), None);
        // A name inside a description is not an encoder.
        assert_eq!(pick_from(" A....D aac x\n V....D other libx264\n"), None);
    }

    #[test]
    fn part_files_sit_beside_the_file() {
        assert_eq!(part_path(Path::new("/a/b.mp4")), Path::new("/a/b.mp4.part"));
    }
}
