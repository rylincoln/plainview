//! Shared test support: synthetic media built with ffmpeg's `lavfi` sources.

use std::path::{Path, PathBuf};
use std::process::Command;

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub enum AudioKind {
    Noise,
    LeftOnlyNoise,
    RightOnlyNoise,
    None,
}

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct MediaSpec {
    pub seconds: f64,
    pub audio: AudioKind,
}

/// Writes a small test video to `dir/name` and returns its path.
#[allow(dead_code)]
pub fn make_media(dir: &Path, name: &str, spec: MediaSpec) -> PathBuf {
    let path = dir.join(name);
    let seconds = spec.seconds;
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc=size=160x120:rate=10:duration={seconds}"));
    let pan = match spec.audio {
        AudioKind::Noise | AudioKind::None => None,
        AudioKind::LeftOnlyNoise => Some("pan=stereo|c0=c0|c1=0*c0"),
        AudioKind::RightOnlyNoise => Some("pan=stereo|c0=0*c0|c1=c0"),
    };
    if !matches!(spec.audio, AudioKind::None) {
        cmd.args(["-f", "lavfi", "-i"]).arg(format!(
            "anoisesrc=amplitude=0.3:seed=1:sample_rate=48000:duration={seconds}"
        ));
    }
    if let Some(pan) = pan {
        cmd.args(["-af", pan]);
    }
    cmd.args(["-c:v", "mpeg4", "-c:a", "aac"]).arg(&path);
    let status = cmd.status().expect("run ffmpeg");
    assert!(status.success(), "ffmpeg could not create test media");
    path
}
