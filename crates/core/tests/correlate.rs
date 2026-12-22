mod common;

use common::{scene, stretched, view};
use plainview_core::correlate::{pair_lag, same_audio, window_lags};
use plainview_core::{HOP, SR};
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
    // The second clock gains 3 hops on the first in every 60 000-hop window.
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

#[test]
fn empty_inputs() {
    let s = scene(1, 100);
    for (a, b) in [(&[][..], &[][..]), (&s[..], &[][..]), (&[][..], &s[..])] {
        let l = pair_lag(a, b);
        assert_eq!(l.hops, 0);
        assert_eq!(l.z, 0.0);
    }
}
