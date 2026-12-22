//! Signal summaries of decoded audio: a log-energy envelope for
//! cross-correlation and a per-second loudness strip.

use crate::{HOP, SR};

/// Frames covered by the moving average that removes slow level changes.
const AVERAGE_FRAMES: usize = 200;

/// Root mean square of each consecutive `hop`-sample frame.
///
/// A trailing partial frame is dropped. `hop` must be non-zero.
pub fn frame_rms(x: &[i16], hop: usize) -> Vec<f32> {
    x.chunks_exact(hop)
        .map(|frame| {
            let sum: u64 = frame
                .iter()
                .map(|&s| u64::from(s.unsigned_abs()).pow(2))
                .sum();
            (sum as f64 / hop as f64).sqrt() as f32
        })
        .collect()
}

/// Log-energy envelope with one value per [`HOP`] samples, with slow level
/// changes removed and scaled to zero mean and unit variance.
pub fn envelope(x: &[i16]) -> Vec<f32> {
    let log: Vec<f32> = frame_rms(x, HOP)
        .into_iter()
        .map(|r| (r + 1.0).log10())
        .collect();
    let mut e = subtract_moving_average(&log);
    standardise(&mut e);
    e
}

/// One digit (`0`-`9`) per whole second, scaled between the 5th and 99.5th
/// percentiles of the recording's own level.
pub fn loudness_strip(x: &[i16]) -> String {
    let db: Vec<f64> = frame_rms(x, SR as usize)
        .into_iter()
        .map(|r| 20.0 * (f64::from(r) + 1.0).log10())
        .collect();
    if db.is_empty() {
        return String::new();
    }

    let mut sorted = db.clone();
    sorted.sort_unstable_by(f64::total_cmp);
    let lo = percentile(&sorted, 5.0);
    let range = (percentile(&sorted, 99.5) - lo).max(1e-6);

    db.iter()
        .map(|&v| {
            let level = ((v - lo) / range).clamp(0.0, 1.0);
            char::from(b'0' + (level * 9.0).round_ties_even() as u8)
        })
        .collect()
}

/// Subtracts from each value the mean of the [`AVERAGE_FRAMES`]-wide window
/// around it (`i - 100 ..= i + 99`), repeating the edge values past the ends.
fn subtract_moving_average(v: &[f32]) -> Vec<f32> {
    let Some(last) = v.len().checked_sub(1) else {
        return Vec::new();
    };
    let half = (AVERAGE_FRAMES / 2) as isize;
    let at = |i: isize| f64::from(v[i.clamp(0, last as isize) as usize]);

    // A running sum keeps this linear in the length of the input.
    let mut sum: f64 = (-half..half).map(at).sum();
    v.iter()
        .zip(0isize..)
        .map(|(&value, i)| {
            let flat = f64::from(value) - sum / AVERAGE_FRAMES as f64;
            sum += at(i + half) - at(i - half);
            flat as f32
        })
        .collect()
}

/// Shifts and scales `v` in place to zero mean and unit variance.
fn standardise(v: &mut [f32]) {
    let n = v.len() as f64;
    let mean = v.iter().map(|&x| f64::from(x)).sum::<f64>() / n;
    let variance = v
        .iter()
        .map(|&x| (f64::from(x) - mean).powi(2))
        .sum::<f64>()
        / n;
    let scale = variance.sqrt() + 1e-9;
    for x in v {
        *x = ((f64::from(*x) - mean) / scale) as f32;
    }
}

/// Percentile of non-empty ascending data, interpolating linearly between the
/// two nearest ranks.
fn percentile(sorted: &[f64], percent: f64) -> f64 {
    let rank = percent / 100.0 * (sorted.len() - 1) as f64;
    let below = rank.floor() as usize;
    let above = (below + 1).min(sorted.len() - 1);
    sorted[below] + (sorted[above] - sorted[below]) * (rank - below as f64)
}
