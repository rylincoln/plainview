//! Shared test support: synthetic media built with ffmpeg's `lavfi` sources,
//! and synthetic envelopes.

use std::path::{Path, PathBuf};
use std::process::Command;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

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
