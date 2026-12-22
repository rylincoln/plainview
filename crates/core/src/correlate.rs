//! Finds how two recordings line up by cross-correlating their audio.

use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};

use crate::{Result, HOP, SR};

/// Length of one envelope hop in seconds.
pub(crate) const HOP_S: f64 = HOP as f64 / SR as f64;

/// Hops in each drift window (10 minutes).
const DRIFT_WINDOW: usize = 60_000;

/// Length of a drift window in seconds.
pub(crate) const DRIFT_WINDOW_S: f64 = DRIFT_WINDOW as f64 * HOP_S;

/// Hops searched either side of the expected lag in each drift window.
const DRIFT_PAD: usize = 500;

/// Samples compared at a time by [`same_audio`] and [`same_audio_overall`]
/// (30 seconds).
const COMPARE_LEN: usize = 30 * SR as usize;

/// How far into the overlap [`same_audio`] prefers to look (10 minutes).
const COMPARE_START: usize = 600 * SR as usize;

/// Samples searched either side of the expected lag by [`same_audio`] and
/// [`same_audio_overall`].
const COMPARE_PAD: usize = 2 * HOP;

/// A window with a lower RMS than this, about one step of 16-bit audio, is
/// silent: whatever is left may be a recorder's idle pattern.
const SILENT_RMS: f64 = 1.0;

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
    /// Lag in seconds over the whole window, with the sign of [`Lag::hops`].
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
/// apart, in one window; 1.0 means they carry the very same audio there. See
/// [`same_audio_overall`] for the recordings as a whole.
///
/// Compares 30 s starting 10 minutes into the overlap, or up to 30 s from its
/// start when the recordings are too short for that. Returns 0.0 when they
/// overlap by a second or less, or when either is silent in the window.
pub fn same_audio(xa: &[i16], xb: &[i16], lag_hops: i64) -> f64 {
    let Some(overlap) = Overlap::new(xa.len(), xb.len(), lag_hops) else {
        return 0.0;
    };
    let (start, len) = if overlap.len >= COMPARE_START + COMPARE_LEN {
        (COMPARE_START, COMPARE_LEN)
    } else {
        (0, overlap.len.min(COMPARE_LEN))
    };
    let (from_a, len_a) = overlap.padded_a(start, len);
    let start_a = overlap.start_a + start;
    let start_b = overlap.start_b + start;
    let window = compare(
        &xa[from_a..from_a + len_a],
        start_a - from_a,
        &xb[start_b..start_b + len],
    );
    match window {
        Window::Compared { score, .. } => score,
        Window::OneSilent | Window::BothSilent => 0.0,
    }
}

/// A recording that is read piece by piece.
#[derive(Clone, Copy)]
pub struct Recording<'a> {
    /// Length in samples.
    pub len: usize,
    /// `read(start, len)` returns that many samples from `start` on. It is
    /// only asked for samples that exist.
    pub read: &'a dyn Fn(usize, usize) -> Result<Vec<i16>>,
}

/// Whether two recordings placed `lag_hops` apart carry the same audio
/// throughout their overlap, as the lowest score of its 30 s chunks; scores
/// are those of [`same_audio`].
///
/// Chunks that are silent in both recordings are skipped. A chunk, or a single
/// second within one, that is silent in only one of them makes the result 0.0,
/// however faint the other is there: next to loud audio, a missing quiet
/// stretch hardly lowers the score. So do an overlap of a second or less and
/// one without any sound. No more than one chunk of each recording is
/// read at a time.
pub fn same_audio_overall(a: &Recording, b: &Recording, lag_hops: i64) -> Result<f64> {
    let Some(overlap) = Overlap::new(a.len, b.len, lag_hops) else {
        return Ok(0.0);
    };
    let mut lowest: Option<f64> = None;
    let mut start = 0;
    while start < overlap.len {
        let left = overlap.len - start;
        // Less than a second at the end is too little to compare by itself.
        let len = if left <= COMPARE_LEN + SR as usize {
            left
        } else {
            COMPARE_LEN
        };
        let (from_a, len_a) = overlap.padded_a(start, len);
        let padded_a = (a.read)(from_a, len_a)?;
        let lead = overlap.start_a + start - from_a;
        let chunk_b = (b.read)(overlap.start_b + start, len)?;
        match compare(&padded_a, lead, &chunk_b) {
            Window::Compared { score, shift } => {
                if has_one_sided_silence(&padded_a, lead as i64 + shift, &chunk_b) {
                    return Ok(0.0);
                }
                lowest = Some(lowest.map_or(score, |l| l.min(score)));
            }
            Window::OneSilent => return Ok(0.0),
            Window::BothSilent => {}
        }
        start += len;
    }
    Ok(lowest.unwrap_or(0.0))
}

/// The stretch, in samples, that two recordings have in common.
struct Overlap {
    start_a: usize,
    start_b: usize,
    len: usize,
    /// Length of all of `a`.
    len_a: usize,
}

impl Overlap {
    /// `None` when there is no more than a second of it.
    fn new(len_a: usize, len_b: usize, lag_hops: i64) -> Option<Self> {
        let lag = usize::try_from(lag_hops.unsigned_abs()).ok()? * HOP;
        let (start_a, start_b) = if lag_hops < 0 { (0, lag) } else { (lag, 0) };
        let len = len_a
            .saturating_sub(start_a)
            .min(len_b.saturating_sub(start_b));
        (len > SR as usize).then_some(Self {
            start_a,
            start_b,
            len,
            len_a,
        })
    }

    /// Start and length in `a` of a window of the overlap, with the search pad
    /// on either side as far as `a` goes.
    fn padded_a(&self, start: usize, len: usize) -> (usize, usize) {
        let from = (self.start_a + start).saturating_sub(COMPARE_PAD);
        let to = (self.start_a + start + len + COMPARE_PAD).min(self.len_a);
        (from, to - from)
    }
}

/// What comparing one window of two recordings shows.
enum Window {
    BothSilent,
    OneSilent,
    Compared {
        /// Peak normalised correlation.
        score: f64,
        /// Where the peak is, in samples: how much later in `a` than expected
        /// the audio of `b` is found.
        shift: i64,
    },
}

/// Compares `b` with the part of `padded_a` that starts at `lead`, searching
/// [`COMPARE_PAD`] samples either way. Where `padded_a` has less than that to
/// spare, the recording ended, and silence stands in for the rest.
fn compare(padded_a: &[i16], lead: usize, b: &[i16]) -> Window {
    let unpadded_a = centred(&padded_a[lead..lead + b.len()]);
    let b = centred(b);
    match (is_silent(&unpadded_a), is_silent(&b)) {
        (true, true) => return Window::BothSilent,
        (false, false) => {}
        _ => return Window::OneSilent,
    }

    let mut a = vec![0.0; COMPARE_PAD - lead];
    a.extend(centred(padded_a));
    a.resize(b.len() + 2 * COMPARE_PAD, 0.0);

    let energy_b = energy(&b);
    let scores: Vec<f64> = correlate_valid(&a, &b)
        .into_iter()
        .zip(sliding_energy(&a, b.len()))
        .map(|(c, energy_a)| c / ((energy_a * energy_b).sqrt() + 1e-9))
        .collect();
    let (at, score) = peak(&scores).expect("a is longer than b");
    Window::Compared {
        score,
        shift: at as i64 - COMPARE_PAD as i64,
    }
}

/// Whether any second of `b` is silent where `a` is not, or the other way
/// round, with `b[0]` lined up with `a[start_a]`. `b` is at least a second
/// long; the part of a second at its end is checked along with what precedes
/// it. Where `b` reaches past either end of `a`, only the rest is compared.
fn has_one_sided_silence(a: &[i16], start_a: i64, b: &[i16]) -> bool {
    const SECOND: usize = SR as usize;
    let last = b.len() - SECOND;
    let within_a = |at: usize| (start_a + at as i64).clamp(0, a.len() as i64) as usize;
    (0..last).step_by(SECOND).chain([last]).any(|at| {
        let second_a = &a[within_a(at)..within_a(at + SECOND)];
        // Each second has its own mean removed, as a mute may leave a
        // constant level.
        is_silent(&centred(second_a)) != is_silent(&centred(&b[at..at + SECOND]))
    })
}

/// Whether the RMS of centred `x` is below [`SILENT_RMS`].
fn is_silent(x: &[f64]) -> bool {
    energy(x) < SILENT_RMS.powi(2) * x.len() as f64
}

/// Sum of squares.
fn energy(x: &[f64]) -> f64 {
    x.iter().map(|v| v * v).sum()
}

/// Cross-correlation at every overlap: index `k` holds the sum over `n` of
/// `a[n + k - (b.len() - 1)] * b[n]`. Empty when either input is empty.
fn correlate_full(a: &[f64], b: &[f64]) -> Vec<f64> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let full_len = a.len() + b.len() - 1;
    let mut corr = correlate_circular([(a, b)], full_len.next_power_of_two());
    // Negative lags wrap around to the end; bring them to the front.
    corr.rotate_right(b.len() - 1);
    corr.truncate(full_len);
    corr
}

/// The part of [`correlate_full`] where `b` lies wholly inside `a`: index `k`
/// holds the sum over `n` of `a[n + k] * b[n]`. Empty when `b` is longer.
fn correlate_valid(a: &[f64], b: &[f64]) -> Vec<f64> {
    if b.is_empty() || b.len() > a.len() {
        return Vec::new();
    }
    let last_lag = a.len() - b.len();
    // The lags are few next to the length of `b`, so many short transforms
    // are much faster than one of the whole length.
    let size = (4 * (last_lag + 1)).next_power_of_two();
    let block = size - last_lag;
    let blocks = b.chunks(block).enumerate().map(|(i, part)| {
        let from = i * block;
        (&a[from..from + part.len() + last_lag], part)
    });
    let mut corr = correlate_circular(blocks, size);
    corr.truncate(last_lag + 1);
    corr
}

/// Sum over the `(a, b)` pairs of their circular cross-correlations of length
/// `size`: index `k` holds the sum over `n` of `a[(n + k) % size] * b[n]`. No
/// input may be longer than `size`.
fn correlate_circular<'a>(
    pairs: impl IntoIterator<Item = (&'a [f64], &'a [f64])>,
    size: usize,
) -> Vec<f64> {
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

    let mut sum = forward.make_output_vec();
    for (a, b) in pairs {
        for ((total, x), y) in sum.iter_mut().zip(spectrum(a)).zip(spectrum(b)) {
            *total += x * y.conj();
        }
    }
    // Both are real for real input; rounding can leave a trace that the
    // inverse transform would reject.
    sum[0].im = 0.0;
    if let Some(nyquist) = sum.last_mut() {
        nyquist.im = 0.0;
    }

    let mut corr = vec![0.0; size];
    planner
        .plan_fft_inverse(size)
        .process(&mut sum, &mut corr)
        .expect("buffers are sized by the plan");
    for v in &mut corr {
        *v /= size as f64;
    }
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
    let mut energy = energy(&x[..len]);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_correlation_is_the_inner_part_of_the_full_one() {
        let signal = |len: usize, step: usize| -> Vec<f64> {
            (0..len).map(|i| ((i * step) % 101) as f64 - 50.0).collect()
        };
        // Equal lengths, a single block, and several with a short last one.
        for (len_a, len_b) in [(1, 1), (40, 40), (50, 7), (1_000, 990), (5_000, 4_900)] {
            let (a, b) = (signal(len_a, 37), signal(len_b, 53));
            let valid = correlate_valid(&a, &b);
            assert_eq!(valid.len(), len_a - len_b + 1);
            for (k, v) in valid.iter().enumerate() {
                let direct: f64 = b.iter().zip(&a[k..]).map(|(y, x)| x * y).sum();
                assert!((v - direct).abs() < 1e-5, "{len_a}, {len_b}, lag {k}");
            }
        }
        assert!(correlate_valid(&signal(3, 1), &signal(4, 1)).is_empty());
        assert!(correlate_valid(&signal(3, 1), &[]).is_empty());
    }
}
