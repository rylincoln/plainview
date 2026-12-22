//! Decides from windowed lags whether two clocks drift apart.

use serde::{Deserialize, Serialize};

use crate::correlate::{DriftWindow, DRIFT_WINDOW_S};

/// Windows below this confidence are not used.
const MIN_Z: f64 = 6.0;
/// Fewest windows a line is fitted through.
const MIN_WINDOWS: usize = 3;
/// A window this close to the first line, in seconds, is an inlier.
const INLIER_S: f64 = 0.25;
/// Smallest share of the usable windows that must be inliers, in percent.
const MIN_INLIER_PERCENT: usize = 60;
/// Every inlier must be this close to the refit line, in seconds.
const MAX_RESIDUAL_S: f64 = 0.05;
/// A total change over the recording below this, in seconds, is no drift.
const STEADY_S: f64 = 0.02;

/// What the windowed lags say about drift.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftStatus {
    /// The drift is negligible.
    Steady,
    /// The lag changes linearly.
    Fitted,
    /// No straight line explains the lags.
    Unstable,
    /// Too few usable windows to tell.
    TooShort,
}

/// The line `lag = intercept_s + slope * t`, with `t` in `b`'s local time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriftFit {
    pub status: DriftStatus,
    /// Seconds of lag change per second of `b`'s local time; zero unless fitted.
    pub slope: f64,
    /// Lag at local time 0.
    pub intercept_s: f64,
}

/// Fits a robust line through `windows` for a recording `duration_s` long.
pub fn fit(windows: &[DriftWindow], duration_s: f64) -> DriftFit {
    let usable: Vec<&DriftWindow> = windows.iter().filter(|w| w.z >= MIN_Z).collect();
    if usable.len() < MIN_WINDOWS {
        return flat(DriftStatus::TooShort, &usable);
    }

    let (slope, intercept_s) = theil_sen(&usable);
    let inliers: Vec<&DriftWindow> = usable
        .iter()
        .copied()
        .filter(|w| residual(w, slope, intercept_s) <= INLIER_S)
        .collect();
    if inliers.len() < MIN_WINDOWS || inliers.len() * 100 < usable.len() * MIN_INLIER_PERCENT {
        return flat(DriftStatus::Unstable, &usable);
    }

    let (slope, intercept_s) = theil_sen(&inliers);
    if inliers
        .iter()
        .any(|w| residual(w, slope, intercept_s) > MAX_RESIDUAL_S)
    {
        return flat(DriftStatus::Unstable, &usable);
    }

    if (slope * duration_s).abs() < STEADY_S {
        return flat(DriftStatus::Steady, &inliers);
    }
    DriftFit {
        status: DriftStatus::Fitted,
        slope,
        intercept_s,
    }
}

/// A fit without slope, at the median lag of `windows`.
fn flat(status: DriftStatus, windows: &[&DriftWindow]) -> DriftFit {
    DriftFit {
        status,
        slope: 0.0,
        intercept_s: median(windows.iter().map(|w| w.lag_s).collect()),
    }
}

/// Theil–Sen line through `windows`, as (slope, intercept).
fn theil_sen(windows: &[&DriftWindow]) -> (f64, f64) {
    let mut slopes = Vec::new();
    for (i, a) in windows.iter().enumerate() {
        for b in &windows[i + 1..] {
            if a.at_s != b.at_s {
                slopes.push((b.lag_s - a.lag_s) / (centre_s(b) - centre_s(a)));
            }
        }
    }
    let slope = median(slopes);
    let intercept = median(
        windows
            .iter()
            .map(|w| w.lag_s - slope * centre_s(w))
            .collect(),
    );
    (slope, intercept)
}

/// The time a window's lag belongs to: measured over the whole window, it is
/// the lag at its centre.
fn centre_s(w: &DriftWindow) -> f64 {
    w.at_s + DRIFT_WINDOW_S / 2.0
}

/// Distance of a window from the line, in seconds of lag.
fn residual(w: &DriftWindow, slope: f64, intercept_s: f64) -> f64 {
    (w.lag_s - (intercept_s + slope * centre_s(w))).abs()
}

/// Median, or 0 when there are no values.
fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    }
}
