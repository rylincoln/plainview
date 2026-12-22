//! Shared test support: synthetic media built with ffmpeg's `lavfi` sources,
//! and synthetic envelopes.

use std::path::{Path, PathBuf};
use std::process::Command;

use plainview_core::SR;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

#[allow(dead_code)]
#[derive(Clone)]
pub enum AudioKind {
    Noise,
    LeftOnlyNoise,
    RightOnlyNoise,
    None,
    /// The given WAV from this many seconds in. If it ends before the clip
    /// does, the picture runs on without audio.
    FromWav(PathBuf, f64),
}

#[allow(dead_code)]
#[derive(Clone)]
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
    match &spec.audio {
        AudioKind::None => {}
        AudioKind::FromWav(wav, start_s) => {
            cmd.args(["-ss", &start_s.to_string(), "-t", &seconds.to_string()])
                .arg("-i")
                .arg(wav);
        }
        AudioKind::Noise | AudioKind::LeftOnlyNoise | AudioKind::RightOnlyNoise => {
            cmd.args(["-f", "lavfi", "-i"]).arg(format!(
                "anoisesrc=amplitude=0.3:seed=1:sample_rate=48000:duration={seconds}"
            ));
        }
    }
    match &spec.audio {
        AudioKind::LeftOnlyNoise => {
            cmd.args(["-af", "pan=stereo|c0=c0|c1=0*c0"]);
        }
        AudioKind::RightOnlyNoise => {
            cmd.args(["-af", "pan=stereo|c0=0*c0|c1=c0"]);
        }
        _ => {}
    }
    cmd.args(["-c:v", "mpeg4", "-c:a", "aac"]).arg(&path);
    let status = cmd.status().expect("run ffmpeg");
    assert!(status.success(), "ffmpeg could not create test media");
    path
}

/// Quiet audio with a loud burst that lasts 0.2 s at each of `bursts_s`.
#[allow(dead_code)]
pub fn quiet_with_bursts(seconds: f64, bursts_s: &[f64]) -> Vec<i16> {
    let mut rng = StdRng::seed_from_u64(5);
    let at = |s: f64| (s * f64::from(SR)) as usize;
    let bursts: Vec<_> = bursts_s.iter().map(|&s| at(s)..at(s + 0.2)).collect();
    (0..at(seconds))
        .map(|i| {
            let loud = bursts.iter().any(|b| b.contains(&i));
            let level = if loud { 25_000 } else { 100 };
            rng.random_range(-level..=level)
        })
        .collect()
}

/// Writes a video of `seconds` whose audio is `wav`, starting `delay_s` into
/// the picture.
#[allow(dead_code)]
pub fn make_media_with_late_audio(path: &Path, seconds: f64, wav: &Path, delay_s: f64) {
    mux(path, seconds, |cmd| {
        cmd.args(["-itsoffset", &delay_s.to_string(), "-i"])
            .arg(wav)
            .args(["-c:a", "aac"]);
    });
}

/// Writes a video of `seconds` with `wav` as its audio, except that the audio
/// between `hole_s.0` and `hole_s.1` is missing: no packets cover that time.
/// What goes is whole packets of 10 ms, those that start inside the hole.
/// The container must be able to hold PCM, as Matroska does.
#[allow(dead_code)]
pub fn make_media_with_audio_hole(path: &Path, seconds: f64, wav: &Path, hole_s: (f64, f64)) {
    mux(path, seconds, |cmd| {
        cmd.arg("-i")
            .arg(wav)
            .arg("-af")
            .arg(format!(
                "asetnsamples=n={}:p=0,aselect='not(between(t,{},{}))'",
                SR / 100,
                hole_s.0,
                hole_s.1
            ))
            .args(["-c:a", "pcm_s16le"]);
    });
}

/// Writes a test picture of `seconds` with the audio that `add_audio` adds.
#[allow(dead_code)]
fn mux(path: &Path, seconds: f64, add_audio: impl FnOnce(&mut Command)) {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc=size=160x120:rate=10:duration={seconds}"));
    add_audio(&mut cmd);
    let status = cmd
        .args(["-c:v", "mpeg4"])
        .arg(path)
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "ffmpeg could not create test media");
}

/// Loud white noise whose level wanders from one tenth of a second to the next.
#[allow(dead_code)]
pub fn noise(seconds: usize) -> Vec<i16> {
    let mut rng = StdRng::seed_from_u64(7);
    let step = SR as usize / 10;
    let levels: Vec<f64> = (0..=seconds * 10)
        .map(|_| 500.0 + 19_500.0 * rng.random::<f64>().powi(2))
        .collect();
    (0..seconds * SR as usize)
        .map(|i| {
            let (at, between) = (i / step, (i % step) as f64 / step as f64);
            let level = levels[at] + (levels[at + 1] - levels[at]) * between;
            (level * (2.0 * rng.random::<f64>() - 1.0)) as i16
        })
        .collect()
}

/// Envelope of an imaginary event: seeded Gaussian noise smoothed over
/// 5 samples, with zero mean and unit variance.
#[allow(dead_code)]
pub fn scene(seed: u64, hops: usize) -> Vec<f32> {
    const SMOOTH: usize = 5;
    let raw = gaussian(seed, hops + SMOOTH - 1);
    let mut e: Vec<f32> = raw
        .windows(SMOOTH)
        .map(|w| w.iter().sum::<f32>() / SMOOTH as f32)
        .collect();
    standardise(&mut e);
    e
}

/// What one camera hears of `scene`: `len` hops from `start` plus its own
/// noise, with zero mean and unit variance. Give every view a `noise_seed`
/// that differs from the scene's seed and from other views' seeds.
#[allow(dead_code)]
pub fn view(scene: &[f32], start: usize, len: usize, noise_seed: u64, noise: f32) -> Vec<f32> {
    let mut e: Vec<f32> = scene[start..start + len]
        .iter()
        .zip(gaussian(noise_seed, len))
        .map(|(s, n)| s + noise * n)
        .collect();
    standardise(&mut e);
    e
}

/// `e` as heard by a clock running at a different rate: output sample `n`
/// reads input position `n * rate`, interpolating linearly.
#[allow(dead_code)]
pub fn stretched(e: &[f32], rate: f64) -> Vec<f32> {
    (0..)
        .map(|n| f64::from(n) * rate)
        .take_while(|&at| at <= e.len() as f64 - 1.0)
        .map(|at| {
            let below = at as usize;
            let above = (below + 1).min(e.len() - 1);
            e[below] + (e[above] - e[below]) * at.fract() as f32
        })
        .collect()
}

/// Seeded standard normal samples (Box-Muller).
#[allow(dead_code)]
fn gaussian(seed: u64, len: usize) -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(seed);
    (0..len)
        .map(|_| {
            let radius = (-2.0 * (1.0 - rng.random::<f64>()).ln()).sqrt();
            let angle = std::f64::consts::TAU * rng.random::<f64>();
            (radius * angle.cos()) as f32
        })
        .collect()
}

#[allow(dead_code)]
fn standardise(e: &mut [f32]) {
    let n = e.len() as f64;
    let mean = e.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
    let variance = e
        .iter()
        .map(|&v| (f64::from(v) - mean).powi(2))
        .sum::<f64>()
        / n;
    for v in e {
        *v = ((f64::from(*v) - mean) / variance.sqrt()) as f32;
    }
}
