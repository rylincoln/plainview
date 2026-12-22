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

/// How much of a recording, in seconds at each end, the lead of its track may
/// miss.
const COVER_SLACK_S: f64 = 1.0;

/// How far a placement can be trusted: as far as the weakest link between the
/// recording and the reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncQuality {
    Good,
    /// Placed at the measured lag, but the match is weak, or it is with a
    /// recording that is itself [`SyncQuality::Low`].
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
    /// Confidence of that alignment alone, as [`Lag::z`].
    pub confidence_z: Option<f64>,
    /// Never better than that of the recording in `synced_via`, so it can be
    /// [`SyncQuality::Low`] although `confidence_z` is high.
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

    /// Whether this recording spans `other` on the timeline, give or take
    /// [`COVER_SLACK_S`] at each end. Durations are in local time.
    fn covers(&self, duration_s: f64, other: &Placement, other_duration_s: f64) -> bool {
        let end = self.timeline_at(duration_s);
        let other_end = other.timeline_at(other_duration_s);
        self.offset_s <= other.offset_s + COVER_SLACK_S && end >= other_end - COVER_SLACK_S
    }

    /// Whether this recording was placed by its audio.
    fn may_share_track(&self) -> bool {
        matches!(self.quality, SyncQuality::Good | SyncQuality::Low)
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
    /// Id of the lead.
    pub id: String,
    /// The lead, whose recording covers all the others, then the others.
    pub source_ids: Vec<String>,
    /// Placement of the lead.
    pub offset_s: f64,
    pub rate: f64,
    /// Loudness strip of the lead; empty when there is no audio.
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
/// A recording joins a track only if it covers the track's lead or the lead
/// covers it, so that the lead's audio can stand for every member's. One that
/// covers the lead without being covered by it becomes the new lead.
///
/// Sources without audio get a track each, and so do those placed by hand:
/// their place is not that of the audio, so no other recording may stand for
/// theirs, nor theirs for another's.
///
/// `same(a_id, b_id, lag_hops)` returns how alike two sources are throughout
/// their overlap, as [`crate::correlate::same_audio_overall`]. `loudness(id)`
/// returns a source's loudness strip; it is not called for
/// [`SyncQuality::NoAudio`]. `duration(id)` returns the length of a source's
/// audio, not of its video, in seconds of local time. It and `same` are only
/// called for sources that may share a track.
pub fn group_tracks(
    placements: &mut [Placement],
    same: &dyn Fn(&str, &str, i64) -> f64,
    loudness: &dyn Fn(&str) -> String,
    duration: &dyn Fn(&str) -> f64,
) -> Vec<Track> {
    // Indices of each track's members, the lead first.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, p) in placements.iter().enumerate() {
        let mut joined = false;
        if p.may_share_track() {
            let duration_s = duration(&p.source_id);
            for group in &mut groups {
                let lead = &placements[group[0]];
                if !lead.may_share_track() {
                    continue;
                }
                let lead_duration_s = duration(&lead.source_id);
                let covered = lead.covers(lead_duration_s, p, duration_s);
                if !covered && !p.covers(duration_s, lead, lead_duration_s) {
                    continue;
                }
                let lag_hops = ((p.offset_s - lead.offset_s) / HOP_S).round() as i64;
                if same(&lead.source_id, &p.source_id, lag_hops) > SAME_AUDIO {
                    group.insert(if covered { group.len() } else { 0 }, i);
                    joined = true;
                    break;
                }
            }
        }
        if !joined {
            groups.push(vec![i]);
        }
    }

    groups
        .into_iter()
        .map(|group| {
            let lead = placements[group[0]].clone();
            for &i in &group {
                placements[i].track_id = lead.source_id.clone();
            }
            Track {
                source_ids: group
                    .iter()
                    .map(|&i| placements[i].source_id.clone())
                    .collect(),
                offset_s: lead.offset_s,
                rate: lead.rate,
                loudness: if lead.quality == SyncQuality::NoAudio {
                    String::new()
                } else {
                    loudness(&lead.source_id)
                },
                id: lead.source_id,
            }
        })
        .collect()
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
    let weak = lag.z < LOW_CONFIDENCE_Z;
    let quality = if weak || placed_a.quality == SyncQuality::Low {
        SyncQuality::Low
    } else {
        SyncQuality::Good
    };
    // A drift measured along a weak link is not worth trusting.
    let (lag_s, slope) = if line.status == DriftStatus::Fitted && !weak {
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
