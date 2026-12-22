//! Finds how two recordings line up by cross-correlating their audio.

use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

use crate::{HOP, SR};

/// Length of one envelope hop in seconds.
pub(crate) const HOP_S: f64 = HOP as f64 / SR as f64;

/// Hops in each drift window (10 minutes).
const DRIFT_WINDOW: usize = 60_000;

/// Hops searched either side of the expected lag in each drift window.
const DRIFT_PAD: usize = 500;

/// Samples compared by [`same_audio`] (30 seconds).
const COMPARE_LEN: i64 = 30 * SR as i64;

/// How far into the overlap [`same_audio`] prefers to look (10 minutes).
const COMPARE_START: i64 = 600 * SR as i64;

/// Samples searched either side of the expected lag by [`same_audio`].
const COMPARE_PAD: i64 = 2 * HOP as i64;

/// Best alignment of two envelopes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lag {
    /// `a[n + hops]` lines up with `b[n]`, so a positive value means `b`
    /// started that many hops after `a`.
    pub hops: i64,
    /// How far the correlation peak stands above the rest, in robust standard
    /// deviations.
    pub z: f64,
}

/// The lag measured again over one stretch of the recording.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DriftWindow {
    /// Start of the window in `b`, in seconds.
    pub at_s: f64,
    /// Lag in seconds, with the sign of [`Lag::hops`].
    pub lag_s: f64,
    /// Confidence, as [`Lag::z`].
    pub z: f64,
}

/// Finds the lag at which envelopes `a` and `b` match best.
///
/// Returns zero lag with zero confidence when either is empty.
pub fn pair_lag(a: &[f32], b: &[f32]) -> Lag {
    let corr = correlate_full(&widen(a), &widen(b));
    match peak(&corr) {
        Some((k, value)) => Lag {
            hops: k as i64 - (b.len() as i64 - 1),
            z: robust_z(&corr, value),
        },
        None => Lag { hops: 0, z: 0.0 },
    }
}

/// Measures the lag again in consecutive 10-minute windows of `b`, near the
/// known `lag_hops`, to reveal clock drift.
///
/// Windows whose search range is not fully inside `a` are skipped.
pub fn window_lags(a: &[f32], b: &[f32], lag_hops: i64) -> Vec<DriftWindow> {
    b.as_chunks::<DRIFT_WINDOW>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(i, window)| {
            let at = i * DRIFT_WINDOW;
            let first_lag = lag_hops - DRIFT_PAD as i64;
            let from = usize::try_from(at as i64 + first_lag).ok()?;
            let searched = a.get(from..from + DRIFT_WINDOW + 2 * DRIFT_PAD)?;
            let corr = correlate_valid(&widen(searched), &widen(window));
            let (k, value) = peak(&corr)?;
            Some(DriftWindow {
                at_s: round_to(at as f64 * HOP_S, 1),
                lag_s: round_to((first_lag + k as i64) as f64 * HOP_S, 2),
                z: round_to(robust_z(&corr, value), 1),
            })
        })
        .collect()
}

/// Peak normalised waveform correlation of two recordings placed `lag_hops`
/// apart; 1.0 means they carry the very same audio.
///
/// Compares 30 s starting 10 minutes into the overlap, or up to 30 s from its
/// start when the recordings are too short for that. Returns 0.0 when they
/// overlap by a second or less.
pub fn same_audio(xa: &[i16], xb: &[i16], lag_hops: i64) -> f64 {
    let (len_a, len_b) = (xa.len() as i64, xb.len() as i64);
    let lag = lag_hops * HOP as i64;
    let overlap_start = (-lag).max(0);

    let mut start_b = overlap_start + COMPARE_START;
    let mut len = COMPARE_LEN;
    if start_b + len > len_b || start_b + lag + len > len_a {
        start_b = overlap_start;
        len = len.min(len_b - start_b).min(len_a - (start_b + lag));
        if len <= i64::from(SR) {
            return 0.0;
        }
    }

    // Both starts are non-negative and both windows fit from here on; only
    // the search pad around `a` can run past the ends.
    let start_a = start_b + lag;
    let padded_from = if start_a >= COMPARE_PAD {
        start_a - COMPARE_PAD
    } else {
        0
    };
    let padded_to = (start_a + len + COMPARE_PAD).min(len_a);
    let a = centred(&xa[padded_from as usize..padded_to as usize]);
    let b = centred(&xb[start_b as usize..(start_b + len) as usize]);

    let energy_b: f64 = b.iter().map(|v| v * v).sum();
    correlate_valid(&a, &b)
        .into_iter()
        .zip(sliding_energy(&a, b.len()))
        .map(|(c, energy_a)| c / ((energy_a * energy_b).sqrt() + 1e-9))
        .fold(f64::NEG_INFINITY, f64::max)
}

/// Cross-correlation at every overlap: index `k` holds the sum over `n` of
/// `a[n + k - (b.len() - 1)] * b[n]`. Empty when either input is empty.
fn correlate_full(a: &[f64], b: &[f64]) -> Vec<f64> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let full_len = a.len() + b.len() - 1;
    let size = full_len.next_power_of_two();
    let mut planner = RealFftPlanner::<f64>::new();
    let forward = planner.plan_fft_forward(size);
    let spectrum = |x: &[f64]| {
        let mut padded = x.to_vec();
        padded.resize(size, 0.0);
        let mut out = forward.make_output_vec();
        forward
            .process(&mut padded, &mut out)
            .expect("buffers are sized by the plan");
        out
    };

    let mut product = spectrum(a);
    for (x, y) in product.iter_mut().zip(spectrum(b)) {
        *x *= y.conj();
    }
    // Both are real for real input; rounding can leave a trace that the
    // inverse transform would reject.
    product[0].im = 0.0;
    if let Some(nyquist) = product.last_mut() {
        nyquist.im = 0.0;
    }

    let mut corr = vec![0.0; size];
    planner
        .plan_fft_inverse(size)
        .process(&mut product, &mut corr)
        .expect("buffers are sized by the plan");
    // Negative lags wrap around to the end; bring them to the front.
    corr.rotate_right(b.len() - 1);
    corr.truncate(full_len);
    for v in &mut corr {
        *v /= size as f64;
    }
    corr
}

/// The part of [`correlate_full`] where `b` lies wholly inside `a`: index `k`
/// holds the sum over `n` of `a[n + k] * b[n]`. Empty when `b` is longer.
fn correlate_valid(a: &[f64], b: &[f64]) -> Vec<f64> {
    if b.is_empty() || b.len() > a.len() {
        return Vec::new();
    }
    let mut corr = correlate_full(a, b);
    corr.truncate(a.len());
    corr.drain(..b.len() - 1);
    corr
}

/// Index and value of the first maximum.
fn peak(corr: &[f64]) -> Option<(usize, f64)> {
    corr.iter()
        .copied()
        .enumerate()
        .reduce(|best, next| if next.1 > best.1 { next } else { best })
}

/// Distance of `peak` from the median of non-empty `corr`, in standard
/// deviations estimated from the median absolute deviation.
fn robust_z(corr: &[f64], peak: f64) -> f64 {
    let mut work = corr.to_vec();
    let centre = median(&mut work);
    for v in &mut work {
        *v = (*v - centre).abs();
    }
    (peak - centre) / (1.4826 * median(&mut work) + 1e-9)
}

/// Median of non-empty `v`, which is reordered.
fn median(v: &mut [f64]) -> f64 {
    let mid = v.len() / 2;
    let even = v.len().is_multiple_of(2);
    let (below, &mut upper, _) = v.select_nth_unstable_by(mid, f64::total_cmp);
    if even {
        let lower = below.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (lower + upper) / 2.0
    } else {
        upper
    }
}

/// Sum of squares of every `len`-sample window of `x`.
fn sliding_energy(x: &[f64], len: usize) -> Vec<f64> {
    let mut energy: f64 = x[..len].iter().map(|v| v * v).sum();
    let mut out = vec![energy];
    for (leaving, entering) in x.iter().zip(&x[len..]) {
        energy += entering * entering - leaving * leaving;
        // Rounding must not take the sum of a silent window below zero.
        out.push(energy.max(0.0));
    }
    out
}

/// Samples with their mean removed.
fn centred(x: &[i16]) -> Vec<f64> {
    let mean = x.iter().map(|&s| f64::from(s)).sum::<f64>() / x.len() as f64;
    x.iter().map(|&s| f64::from(s) - mean).collect()
}

fn widen(x: &[f32]) -> Vec<f64> {
    x.iter().map(|&v| f64::from(v)).collect()
}

fn round_to(v: f64, decimals: i32) -> f64 {
    let scale = 10f64.powi(decimals);
    (v * scale).round_ties_even() / scale
}
