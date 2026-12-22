//! Places every recording on one shared timeline.
//!
//! Timeline time `T` starts at the earliest recording; a recording's own time
//! is `local = (T - offset_s) * rate`.

use serde::{Deserialize, Serialize};

use crate::correlate::{pair_lag, window_lags, DriftWindow, Lag, HOP_S};
use crate::drift::{fit, DriftStatus};

/// Links below this confidence are marked [`SyncQuality::Low`].
pub const LOW_CONFIDENCE_Z: f64 = 12.0;

/// Waveform correlation above which two recordings carry the same audio.
const SAME_AUDIO: f64 = 0.9;

/// How far a placement can be trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncQuality {
    Good,
    /// Placed at the measured lag, but the match is weak.
    Low,
    /// There was no audio to place it by.
    NoAudio,
    /// Placed by hand.
    Manual,
}

/// One recording to place.
#[derive(Clone, Copy, Debug)]
pub struct SyncInput<'a> {
    pub id: &'a str,
    /// Audio envelope; empty when the recording has no audio.
    pub envelope: &'a [f32],
    pub duration_s: f64,
}

/// Where a recording sits on the timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub source_id: String,
    /// Timeline time at which the recording starts.
    pub offset_s: f64,
    /// Seconds of local time per second of timeline.
    pub rate: f64,
    /// The recording this one was aligned with; `None` for the reference.
    pub synced_via: Option<String>,
    /// Confidence of that alignment, as [`Lag::z`].
    pub confidence_z: Option<f64>,
    pub quality: SyncQuality,
    /// Lags against `synced_via` through the recording.
    pub drift: Vec<DriftWindow>,
    pub drift_status: DriftStatus,
    /// The [`Track`] that holds this recording's audio.
    pub track_id: String,
}

impl Placement {
    /// The recording's own time at timeline time `t`.
    pub fn local_at(&self, t: f64) -> f64 {
        (t - self.offset_s) * self.rate
    }

    /// The timeline time of the recording's own time `local`.
    pub fn timeline_at(&self, local: f64) -> f64 {
        local / self.rate + self.offset_s
    }

    /// A placement at the start of the timeline, linked to nothing.
    fn unlinked(id: &str, quality: SyncQuality, drift_status: DriftStatus) -> Self {
        Self {
            source_id: id.to_string(),
            offset_s: 0.0,
            rate: 1.0,
            synced_via: None,
            confidence_z: None,
            quality,
            drift: Vec::new(),
            drift_status,
            track_id: id.to_string(),
        }
    }
}

/// One audio recording, shared by every source that carries it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Id of the first member.
    pub id: String,
    pub source_ids: Vec<String>,
    /// Placement of the first member.
    pub offset_s: f64,
    pub rate: f64,
    /// Loudness strip; empty when there is no audio.
    pub loudness: String,
}

/// A complete sync.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncResult {
    pub reference_id: String,
    pub placements: Vec<Placement>,
    pub tracks: Vec<Track>,
}

/// Places every input on one timeline, in input order.
///
/// The first input with audio is the reference. The others are chained out
/// from it, each time along the most confident link to a placed recording.
pub fn solve(inputs: &[SyncInput]) -> Vec<Placement> {
    let mut placements: Vec<Placement> = inputs
        .iter()
        .map(|i| Placement::unlinked(i.id, SyncQuality::NoAudio, DriftStatus::TooShort))
        .collect();
    let mut waiting: Vec<usize> = (0..inputs.len())
        .filter(|&i| !inputs[i].envelope.is_empty())
        .collect();
    if waiting.is_empty() {
        return placements;
    }

    let lags = all_lags(inputs, &waiting);
    let reference = waiting.remove(0);
    placements[reference] =
        Placement::unlinked(inputs[reference].id, SyncQuality::Good, DriftStatus::Steady);
    let mut placed = vec![reference];
    while let Some((a, b)) = best_link(&lags, &placed, &waiting) {
        placements[b] = follow_link(&inputs[a], &placements[a], &inputs[b], lags[a][b]);
        waiting.retain(|&i| i != b);
        placed.push(b);
    }

    let earliest = placed
        .iter()
        .map(|&i| placements[i].offset_s)
        .fold(f64::INFINITY, f64::min);
    for &i in &placed {
        let p = &mut placements[i];
        p.offset_s = ((p.offset_s - earliest) * 1000.0).round() / 1000.0;
    }
    placements
}

/// Groups recordings that carry the very same audio into tracks, and sets each
/// placement's `track_id`.
///
/// `same(a_id, b_id, lag_hops)` returns the waveform correlation of two
/// sources, as [`crate::correlate::same_audio`]. `loudness(id)` returns a
/// source's loudness strip. Neither is called for sources without audio, which
/// get a track each.
pub fn group_tracks(
    placements: &mut [Placement],
    same: &dyn Fn(&str, &str, i64) -> f64,
    loudness: &dyn Fn(&str) -> String,
) -> Vec<Track> {
    let mut tracks: Vec<Track> = Vec::new();
    // Indices of the tracks that have audio to compare with.
    let mut audible: Vec<usize> = Vec::new();
    for p in placements {
        let has_audio = p.quality != SyncQuality::NoAudio;
        let twin = audible.iter().copied().find(|&t| {
            let first = &tracks[t];
            let lag_hops = ((p.offset_s - first.offset_s) / HOP_S).round() as i64;
            has_audio && same(&first.id, &p.source_id, lag_hops) > SAME_AUDIO
        });
        if let Some(t) = twin {
            tracks[t].source_ids.push(p.source_id.clone());
            p.track_id = tracks[t].id.clone();
            continue;
        }

        if has_audio {
            audible.push(tracks.len());
        }
        tracks.push(Track {
            id: p.source_id.clone(),
            source_ids: vec![p.source_id.clone()],
            offset_s: p.offset_s,
            rate: p.rate,
            loudness: if has_audio {
                loudness(&p.source_id)
            } else {
                String::new()
            },
        });
        p.track_id = p.source_id.clone();
    }
    tracks
}

/// Lags between every two of the inputs at `indices`: `[a][b]` is the lag of
/// `b` against `a`.
fn all_lags(inputs: &[SyncInput], indices: &[usize]) -> Vec<Vec<Lag>> {
    let none = Lag { hops: 0, z: 0.0 };
    let mut lags = vec![vec![none; inputs.len()]; inputs.len()];
    for (n, &a) in indices.iter().enumerate() {
        for &b in &indices[n + 1..] {
            let lag = pair_lag(inputs[a].envelope, inputs[b].envelope);
            lags[a][b] = lag;
            lags[b][a] = Lag {
                hops: -lag.hops,
                z: lag.z,
            };
        }
    }
    lags
}

/// The most confident link from a placed to a waiting input; the first one
/// when several tie.
fn best_link(lags: &[Vec<Lag>], placed: &[usize], waiting: &[usize]) -> Option<(usize, usize)> {
    placed
        .iter()
        .flat_map(|&a| waiting.iter().map(move |&b| (a, b)))
        .reduce(|best, next| {
            if lags[next.0][next.1].z > lags[best.0][best.1].z {
                next
            } else {
                best
            }
        })
}

/// Places `b` by its `lag` against the already placed `a`. The offset is on
/// `a`'s scale, not yet relative to the earliest recording.
fn follow_link(a: &SyncInput, placed_a: &Placement, b: &SyncInput, lag: Lag) -> Placement {
    let drift = window_lags(a.envelope, b.envelope, lag.hops);
    let line = fit(&drift, b.duration_s);
    let quality = if lag.z < LOW_CONFIDENCE_Z {
        SyncQuality::Low
    } else {
        SyncQuality::Good
    };
    // A drift measured along a weak link is not worth trusting.
    let (lag_s, slope) = if line.status == DriftStatus::Fitted && quality == SyncQuality::Good {
        (line.intercept_s, line.slope)
    } else {
        (lag.hops as f64 * HOP_S, 0.0)
    };
    Placement {
        // The lag is in a's local time.
        offset_s: placed_a.timeline_at(lag_s),
        rate: placed_a.rate / (1.0 + slope),
        synced_via: Some(a.id.to_string()),
        confidence_z: Some(lag.z),
        drift,
        ..Placement::unlinked(b.id, quality, line.status)
    }
}
