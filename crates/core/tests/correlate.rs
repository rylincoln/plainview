mod common;

use common::{scene, stretched, view};
use plainview_core::correlate::{pair_lag, same_audio, same_audio_overall, window_lags, Recording};
use plainview_core::{Error, HOP, SR};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

/// Two noisy views of one scene; the second starts 9 063 hops later.
fn offset_pair() -> (Vec<f32>, Vec<f32>) {
    let s = scene(1, 240_000);
    (
        view(&s, 0, 240_000, 2, 0.5),
        view(&s, 9_063, 200_000, 3, 0.5),
    )
}

/// Seeded white noise as 16-bit audio.
fn noise_audio(seed: u64, samples: usize) -> Vec<i16> {
    let mut rng = StdRng::seed_from_u64(seed);
    (0..samples)
        .map(|_| rng.random_range(-8_000..=8_000))
        .collect()
}

#[test]
fn finds_known_lag() {
    let (a, b) = offset_pair();
    let l = pair_lag(&a, &b);
    assert_eq!(l.hops, 9_063);
    assert!(l.z > 20.0, "z = {}", l.z);
}

#[test]
fn negative_lag_when_b_starts_first() {
    let (a, b) = offset_pair();
    let l = pair_lag(&b, &a);
    assert_eq!(l.hops, -9_063);
    assert!(l.z > 20.0, "z = {}", l.z);
}

#[test]
fn unrelated_audio_scores_low() {
    let l = pair_lag(&scene(1, 240_000), &scene(99, 240_000));
    assert!(l.z < 12.0, "z = {}", l.z);
}

#[test]
fn non_overlapping_views_score_low() {
    let s = scene(1, 240_000);
    let l = pair_lag(
        &view(&s, 0, 100_000, 2, 0.5),
        &view(&s, 140_000, 100_000, 3, 0.5),
    );
    assert!(l.z < 12.0, "z = {}", l.z);
}

#[test]
fn window_lags_steady() {
    let (a, b) = offset_pair();
    let windows = window_lags(&a, &b, 9_063);
    assert!(windows.len() >= 3, "{windows:?}");
    for (i, w) in windows.iter().enumerate() {
        assert_eq!(w.at_s, 600.0 * i as f64);
        assert!((w.lag_s - 90.63).abs() < 0.011, "{w:?}");
    }
}

#[test]
fn window_lags_follow_clock_drift() {
    // The second clock runs slow: it falls 3 hops behind the first in every
    // 60 000-hop window, so the lag grows.
    let s = scene(1, 240_000);
    let b = stretched(&s[1_000..], 1.000_05);
    let windows = window_lags(&s, &b, 1_000);
    assert_eq!(windows.len(), 3, "{windows:?}");
    let drift = windows[2].lag_s - windows[0].lag_s;
    assert!((drift - 0.06).abs() < 0.021, "{windows:?}");
}

#[test]
fn window_lags_short_input_is_empty() {
    let s = scene(1, 240_000);
    assert!(window_lags(&s, &s[..30_000], 0).is_empty());
    assert!(window_lags(&[], &[], 0).is_empty());
}

#[test]
fn same_audio_identical() {
    let x = noise_audio(1, 60 * SR as usize);
    let score = same_audio(&x, &x, 0);
    assert!(score > 0.99, "score = {score}");
}

#[test]
fn same_audio_identical_at_either_sign_of_lag() {
    let x = noise_audio(1, 60 * SR as usize);
    let later = &x[700 * HOP..];
    let positive = same_audio(&x, later, 700);
    let negative = same_audio(later, &x, -700);
    assert!(positive > 0.99, "score = {positive}");
    assert!(negative > 0.99, "score = {negative}");
}

#[test]
fn same_audio_different() {
    let samples = 60 * SR as usize;
    let score = same_audio(&noise_audio(1, samples), &noise_audio(2, samples), 0);
    assert!(score < 0.2, "score = {score}");
}

#[test]
fn same_audio_prefers_the_window_ten_minutes_in() {
    // Same recording for the first ten minutes, different ones after that.
    let shared = noise_audio(1, 600 * SR as usize);
    let with_tail = |seed| [shared.clone(), noise_audio(seed, 31 * SR as usize)].concat();
    let score = same_audio(&with_tail(2), &with_tail(3), 0);
    assert!(score < 0.2, "score = {score}");
}

#[test]
fn same_audio_too_short_is_zero() {
    let x = noise_audio(1, SR as usize / 2);
    assert_eq!(same_audio(&x, &x, 0), 0.0);
    assert_eq!(same_audio(&x, &x, 5_000), 0.0);
    assert_eq!(same_audio(&x, &x, -5_000), 0.0);
    assert_eq!(same_audio(&[], &[], 0), 0.0);
}

/// [`same_audio_overall`] of two recordings that are in memory.
fn overall(a: &[i16], b: &[i16], lag_hops: i64) -> f64 {
    let read_a = |start: usize, len: usize| Ok(a[start..start + len].to_vec());
    let read_b = |start: usize, len: usize| Ok(b[start..start + len].to_vec());
    let recording = |len, read| Recording { len, read };
    same_audio_overall(
        &recording(a.len(), &read_a),
        &recording(b.len(), &read_b),
        lag_hops,
    )
    .unwrap()
}

/// `x` with silence from `from_s` to `to_s`.
fn muted(x: &[i16], from_s: usize, to_s: usize) -> Vec<i16> {
    let mut out = x.to_vec();
    out[from_s * SR as usize..to_s * SR as usize].fill(0);
    out
}

/// A recorder's idle noise: seeded values of -1, 0 and 1.
fn idle(seed: u64, samples: usize) -> Vec<i16> {
    let mut rng = StdRng::seed_from_u64(seed);
    (0..samples).map(|_| rng.random_range(-1..=1)).collect()
}

#[test]
fn overall_same_for_identical_recordings() {
    let x = noise_audio(1, 1_200 * SR as usize);
    let score = overall(&x, &x, 0);
    assert!(score > 0.99, "score = {score}");
    // A lag either way, and an end that fills no whole chunk.
    let x = &x[..130 * SR as usize];
    let later = &x[700 * HOP..];
    for (a, b, lag) in [(x, later, 700), (later, x, -700)] {
        let score = overall(a, b, lag);
        assert!(score > 0.99, "lag {lag}: score = {score}");
    }
}

#[test]
fn overall_same_despite_a_lag_that_is_slightly_off() {
    // Lags are whole hops, so the first and last samples may have no partner.
    let x = noise_audio(1, 61 * SR as usize);
    for (a, b) in [(&x[..], &x[90..]), (&x[90..], &x[..])] {
        let score = overall(a, b, 0);
        assert!(score > 0.98, "score = {score}");
    }
}

#[test]
fn overall_differs_when_one_is_muted_later_on() {
    let x = noise_audio(1, 1_200 * SR as usize);
    let cut = muted(&x, 650, 1_200);
    // What the single window cannot see.
    assert!(same_audio(&x, &cut, 0) > 0.99);
    assert_eq!(overall(&x, &cut, 0), 0.0);
    assert_eq!(overall(&cut, &x, 0), 0.0);
}

#[test]
fn overall_differs_when_only_the_last_seconds_do() {
    let x = noise_audio(1, 65 * SR as usize);
    assert_eq!(overall(&x, &muted(&x, 60, 65), 0), 0.0);
}

#[test]
fn a_shared_idle_pattern_is_not_the_same_audio() {
    let pattern = idle(9, 700 * SR as usize);
    let with_tail = |seed| [pattern.clone(), noise_audio(seed, 60 * SR as usize)].concat();
    let (a, b) = (with_tail(2), with_tail(3));
    assert_eq!(same_audio(&a, &b, 0), 0.0);
    let score = overall(&a, &b, 0);
    assert!(score < 0.9, "score = {score}");
    // Nothing but the pattern proves nothing.
    assert_eq!(overall(&pattern, &pattern, 0), 0.0);
}

#[test]
fn overall_ignores_stretches_silent_in_both() {
    let x = muted(&noise_audio(1, 300 * SR as usize), 60, 200);
    let mut y = x.clone();
    // Each has idle noise of its own in the silence.
    let gap = 60 * SR as usize..200 * SR as usize;
    y[gap.clone()].copy_from_slice(&idle(4, gap.len()));
    let score = overall(&x, &y, 0);
    assert!(score > 0.99, "score = {score}");
}

/// 90 s in which every 30 s has 5 s of loud noise, then 25 s of quiet noise.
fn mostly_quiet() -> Vec<i16> {
    let second = SR as usize;
    let mut x = noise_audio(1, 90 * second);
    for (i, sample) in x.iter_mut().enumerate() {
        if i / second % 30 >= 5 {
            *sample /= 10;
        }
    }
    x
}

#[test]
fn overall_differs_when_only_the_quiet_stretches_are_muted() {
    let x = mostly_quiet();
    let cut = (0..3).fold(x.clone(), |cut, n| muted(&cut, 30 * n + 5, 30 * n + 30));
    assert_eq!(overall(&x, &cut, 0), 0.0);
    assert_eq!(overall(&cut, &x, 0), 0.0);
}

#[test]
fn overall_differs_when_a_few_seconds_are_muted() {
    let x = mostly_quiet();
    // Loud, quiet, and the last seconds of all.
    for (from_s, to_s) in [(31, 34), (45, 48), (87, 90)] {
        let cut = muted(&x, from_s, to_s);
        assert_eq!(overall(&x, &cut, 0), 0.0, "{from_s} s to {to_s} s");
        assert_eq!(overall(&cut, &x, 0), 0.0, "{from_s} s to {to_s} s");
        // The same where the recordings start at different times.
        let later = &cut[700 * HOP..];
        assert_eq!(overall(&x, later, 700), 0.0, "{from_s} s to {to_s} s");
        assert_eq!(overall(later, &x, -700), 0.0, "{from_s} s to {to_s} s");
    }
}

#[test]
fn overall_sees_a_mute_that_leaves_a_constant_level() {
    let x = mostly_quiet();
    let mut cut = x.clone();
    cut[45 * SR as usize..48 * SR as usize].fill(12);
    assert_eq!(overall(&x, &cut, 0), 0.0);
}

#[test]
fn overall_same_for_identical_quiet_stretches() {
    let x = mostly_quiet();
    let score = overall(&x, &x, 0);
    assert!(score > 0.99, "score = {score}");
    // Silence in both does not count against them, even at a lag that is
    // slightly off.
    let gaps = muted(&muted(&x, 10, 20), 62, 64);
    for (a, b) in [(&gaps[..], &gaps[..]), (&gaps[90..], &gaps[..])] {
        let score = overall(a, b, 0);
        assert!(score > 0.98, "score = {score}");
    }
}

#[test]
fn overall_too_short_is_zero() {
    let x = noise_audio(1, SR as usize / 2);
    for lag in [0, 5_000, -5_000] {
        assert_eq!(overall(&x, &x, lag), 0.0);
    }
    assert_eq!(overall(&[], &[], 0), 0.0);
}

#[test]
fn overall_reports_a_failed_read() {
    let x = noise_audio(1, 60 * SR as usize);
    let good = |start: usize, len: usize| Ok(x[start..start + len].to_vec());
    let bad = |_, _| Err(Error::BadCase("unreadable".to_string()));
    let len = x.len();
    let result = same_audio_overall(
        &Recording { len, read: &good },
        &Recording { len, read: &bad },
        0,
    );
    assert!(matches!(result, Err(Error::BadCase(_))), "{result:?}");
}

#[test]
fn empty_inputs() {
    let s = scene(1, 100);
    for (a, b) in [(&[][..], &[][..]), (&s[..], &[][..]), (&[][..], &s[..])] {
        let l = pair_lag(a, b);
        assert_eq!(l.hops, 0);
        assert_eq!(l.z, 0.0);
    }
}
