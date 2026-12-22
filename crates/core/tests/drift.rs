use plainview_core::correlate::DriftWindow;
use plainview_core::drift::{fit, DriftStatus};

fn w(at_s: f64, lag_s: f64) -> DriftWindow {
    DriftWindow {
        at_s,
        lag_s,
        z: 50.0,
    }
}

/// Windows 600 s apart, starting at local time 0.
fn every_ten_minutes(lags: &[f64]) -> Vec<DriftWindow> {
    lags.iter()
        .enumerate()
        .map(|(i, &lag)| w(600.0 * i as f64, lag))
        .collect()
}

/// -90.60 falling 0.01 per 600 s over six windows.
fn falling() -> Vec<DriftWindow> {
    every_ten_minutes(&[-90.60, -90.61, -90.62, -90.63, -90.64, -90.65])
}

#[test]
fn fewer_than_three_windows_is_too_short() {
    let f = fit(&[w(0.0, 1.0), w(600.0, 1.0)], 1500.0);
    assert_eq!(f.status, DriftStatus::TooShort);
    assert_eq!(f.slope, 0.0);
    assert_eq!(f.intercept_s, 1.0);

    let empty = fit(&[], 1500.0);
    assert_eq!(empty.status, DriftStatus::TooShort);
    assert_eq!(empty.slope, 0.0);
    assert_eq!(empty.intercept_s, 0.0);
}

#[test]
fn flat_is_steady() {
    let f = fit(&every_ten_minutes(&[0.67; 5]), 3600.0);
    assert_eq!(f.status, DriftStatus::Steady);
    assert_eq!(f.slope, 0.0);
    assert_eq!(f.intercept_s, 0.67);
}

#[test]
fn linear_is_fitted() {
    let f = fit(&falling(), 4900.0);
    assert_eq!(f.status, DriftStatus::Fitted);
    assert!((f.slope + 0.01 / 600.0).abs() < 2e-6);
    assert!((f.intercept_s + 90.60).abs() < 0.011);
}

#[test]
fn intercept_is_the_lag_at_local_time_zero() {
    // A window's lag is the one at its centre, 300 s after its start.
    let lag_at = |t: f64| 12.345 + 5e-5 * t;
    let lags: Vec<f64> = (0..6)
        .map(|i| lag_at(600.0 * f64::from(i) + 300.0))
        .collect();
    let f = fit(&every_ten_minutes(&lags), 3600.0);
    assert_eq!(f.status, DriftStatus::Fitted);
    assert!((f.slope - 5e-5).abs() < 1e-9, "{f:?}");
    assert!((f.intercept_s - 12.345).abs() < 0.001, "{f:?}");
}

#[test]
fn one_wild_window_is_ignored() {
    let mut ws = falling();
    ws.push(w(3600.0, -95.21));
    let f = fit(&ws, 4900.0);
    assert_eq!(f.status, DriftStatus::Fitted);
    assert!((f.slope + 0.01 / 600.0).abs() < 2e-6);
    assert!((f.intercept_s + 90.60).abs() < 0.011);
}

#[test]
fn tiny_drift_is_steady() {
    // 0.001 s per window is about 0.008 s over the whole duration.
    let ws = every_ten_minutes(&[0.500, 0.501, 0.502, 0.503, 0.504]);
    let f = fit(&ws, 4900.0);
    assert_eq!(f.status, DriftStatus::Steady);
    assert_eq!(f.slope, 0.0);
    assert_eq!(f.intercept_s, 0.502);
}

#[test]
fn scattered_is_unstable() {
    let f = fit(&every_ten_minutes(&[0.1, 2.4, -1.7, 3.3, 0.9]), 3600.0);
    assert_eq!(f.status, DriftStatus::Unstable);
    assert_eq!(f.slope, 0.0);
    assert_eq!(f.intercept_s, 0.9);

    // Within 0.25 s of the line, so an inlier, but more than 0.05 s from the refit.
    let bent = fit(&every_ten_minutes(&[0.0, 0.0, 0.0, 0.0, 0.15]), 3600.0);
    assert_eq!(bent.status, DriftStatus::Unstable);
    assert_eq!(bent.slope, 0.0);
    assert_eq!(bent.intercept_s, 0.0);
}

#[test]
fn low_confidence_windows_are_not_used() {
    // Enough junk to make the fit unstable if it were counted.
    let junk: Vec<DriftWindow> = [3.0, -4.0, 7.0, -2.0, 5.0, -6.0, 8.0]
        .iter()
        .enumerate()
        .map(|(i, &lag)| DriftWindow {
            at_s: 600.0 * i as f64,
            lag_s: lag,
            z: 5.9,
        })
        .collect();
    let mut ws = falling();
    ws.extend(junk.clone());
    assert_eq!(fit(&ws, 4900.0), fit(&falling(), 4900.0));

    // z = 6.0 is still used; two usable windows are too few.
    let mut few = junk;
    few.push(w(0.0, 1.0));
    few.push(DriftWindow {
        at_s: 600.0,
        lag_s: 2.0,
        z: 6.0,
    });
    let f = fit(&few, 4900.0);
    assert_eq!(f.status, DriftStatus::TooShort);
    assert_eq!(f.intercept_s, 1.5);
}
