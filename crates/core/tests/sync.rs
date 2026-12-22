mod common;

use std::cell::RefCell;

use common::{scene, stretched, view};
use plainview_core::drift::DriftStatus;
use plainview_core::sync::{
    group_tracks, solve, Placement, SyncInput, SyncQuality, LOW_CONFIDENCE_Z,
};

/// Length of the synthetic event: 60 minutes.
const SCENE: usize = 360_000;

fn input<'a>(id: &'a str, envelope: &'a [f32]) -> SyncInput<'a> {
    SyncInput {
        id,
        envelope,
        duration_s: envelope.len() as f64 * 0.01,
    }
}

fn placement(id: &str, offset_s: f64, rate: f64, quality: SyncQuality) -> Placement {
    Placement {
        source_id: id.to_string(),
        offset_s,
        rate,
        synced_via: None,
        confidence_z: None,
        quality,
        drift: Vec::new(),
        drift_status: DriftStatus::Steady,
        track_id: id.to_string(),
    }
}

#[test]
fn three_cameras_known_offsets() {
    let s = scene(1, SCENE);
    let a = view(&s, 0, 340_000, 11, 0.5);
    let b = view(&s, 2, 340_000, 12, 0.5);
    let c = view(&s, 9_063, 340_000, 13, 0.5);

    let placed = solve(&[input("a", &a), input("b", &b), input("c", &c)]);

    let ids: Vec<&str> = placed.iter().map(|p| p.source_id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c"]);
    for (p, expected) in placed.iter().zip([0.0, 0.02, 90.63]) {
        assert!((p.offset_s - expected).abs() < 0.011, "{p:?}");
        assert_eq!(p.quality, SyncQuality::Good);
        assert_eq!(p.rate, 1.0);
        assert_eq!(p.track_id, p.source_id);
    }
    assert_eq!(placed.iter().filter(|p| p.synced_via.is_none()).count(), 1);
}

#[test]
fn earliest_camera_is_zero_even_if_not_reference() {
    let s = scene(1, SCENE);
    let late = view(&s, 9_063, 300_000, 11, 0.5);
    let early = view(&s, 0, 300_000, 12, 0.5);

    let placed = solve(&[input("late", &late), input("early", &early)]);

    assert_eq!(placed[0].synced_via, None);
    assert!((placed[0].offset_s - 90.63).abs() < 0.011);
    assert_eq!(placed[1].offset_s, 0.0);
}

#[test]
fn drifting_camera_gets_rate() {
    const RATE: f64 = 1.00005;
    let s = scene(1, SCENE);
    let env_a = view(&s, 0, SCENE, 11, 0.3);
    let env_b = stretched(&view(&s, 9_063, SCENE - 9_063, 12, 0.3), RATE);

    let placed = solve(&[input("a", &env_a), input("b", &env_b)]);
    let (a, p) = (&placed[0], &placed[1]);

    assert_eq!(p.drift_status, DriftStatus::Fitted);
    assert!((p.rate - 1.0 / RATE).abs() < 2e-5, "rate {}", p.rate);
    // Sample n of b was read from scene position 9_063 + n * RATE, and a's
    // local time is scene time.
    let expected_b_local = (3000.0 - 90.63) / RATE;
    let b_local = p.local_at(a.timeline_at(3000.0));
    assert!((b_local - expected_b_local).abs() < 0.05, "{b_local}");
}

#[test]
fn drifting_link_passes_its_rate_on() {
    const RATE: f64 = 1.00005;
    let s = scene(1, SCENE);
    // b drifts against a; c shares b's clock and overlaps a too little to
    // link to it directly.
    let env_a = view(&s, 0, 260_000, 11, 0.3);
    let slow = stretched(&s, RATE);
    let env_b = view(&slow, 5_000, 350_000, 12, 0.3);
    let env_c = view(&slow, 262_000, 90_000, 13, 0.3);

    let placed = solve(&[input("a", &env_a), input("b", &env_b), input("c", &env_c)]);
    let (b, c) = (&placed[1], &placed[2]);

    assert_eq!(b.drift_status, DriftStatus::Fitted);
    assert_eq!(c.synced_via.as_deref(), Some("b"));
    assert_eq!(c.quality, SyncQuality::Good);
    assert_eq!(c.rate, b.rate);
    // c's first sample is scene position 262_000 * RATE.
    let expected = 2620.0 * RATE;
    assert!((c.offset_s - expected).abs() < 0.05, "{}", c.offset_s);
}

#[test]
fn local_and_timeline_are_inverse() {
    let p = placement("a", 90.63, 1.00005, SyncQuality::Good);
    for t in [0.0, 90.63, 1234.5, 7200.0] {
        assert!((p.timeline_at(p.local_at(t)) - t).abs() < 1e-9);
    }
    assert_eq!(p.local_at(90.63), 0.0);
    assert!((p.local_at(1090.63) - 1000.05).abs() < 1e-9);
}

#[test]
fn unrelated_camera_is_low() {
    let a = view(&scene(1, SCENE), 0, SCENE, 11, 0.5);
    let b = view(&scene(2, SCENE), 0, SCENE, 12, 0.5);

    let placed = solve(&[input("a", &a), input("b", &b)]);

    assert_eq!(placed[1].quality, SyncQuality::Low);
    assert_eq!(placed[1].synced_via.as_deref(), Some("a"));
    assert!(placed[1].confidence_z.unwrap() < LOW_CONFIDENCE_Z);
    assert_eq!(placed[1].rate, 1.0);
}

#[test]
fn a_camera_placed_by_a_low_one_is_low_too() {
    // b has nothing to do with a; c hears what b hears, on a drifting clock.
    let other = scene(2, SCENE);
    let a = view(&scene(1, SCENE), 0, SCENE, 11, 0.5);
    let b = view(&other, 0, SCENE, 12, 0.3);
    let c = stretched(&view(&other, 9_063, SCENE - 9_063, 13, 0.3), 1.000_05);

    let placed = solve(&[input("a", &a), input("b", &b), input("c", &c)]);
    let weak = placed[1..]
        .iter()
        .find(|p| p.synced_via.as_deref() == Some("a"));
    let strong = placed[1..]
        .iter()
        .find(|p| p.synced_via.as_deref() != Some("a"));
    let (weak, strong) = (weak.unwrap(), strong.unwrap());

    assert_eq!(weak.quality, SyncQuality::Low);
    // Its own link is strong, and trusted for the drift along it.
    assert!(strong.confidence_z.unwrap() > LOW_CONFIDENCE_Z);
    assert_eq!(strong.drift_status, DriftStatus::Fitted);
    assert_ne!(strong.rate, 1.0);
    assert_eq!(strong.quality, SyncQuality::Low);
}

#[test]
fn low_link_ignores_fitted_drift() {
    // Noise and drift bring the overall peak below the threshold, yet the
    // 10-minute windows are clear enough to fit a line through.
    let s = scene(1, SCENE);
    let b = view(&stretched(&s, 1.0002), 0, 340_000, 12, 10.0);

    let placed = solve(&[input("a", &s), input("b", &b)]);

    let p = &placed[1];
    assert_eq!(p.quality, SyncQuality::Low, "z {:?}", p.confidence_z);
    assert_eq!(p.drift_status, DriftStatus::Fitted);
    assert!(!p.drift.is_empty());
    assert_eq!(p.rate, 1.0);
}

#[test]
fn empty_envelope_is_no_audio() {
    let s = scene(1, SCENE);
    let late = view(&s, 9_063, 300_000, 11, 0.5);
    let later = view(&s, 10_063, 300_000, 12, 0.5);

    let placed = solve(&[
        input("silent", &[]),
        input("late", &late),
        input("later", &later),
    ]);

    let p = &placed[0];
    assert_eq!(p.source_id, "silent");
    assert_eq!(p.quality, SyncQuality::NoAudio);
    assert_eq!(p.offset_s, 0.0);
    assert_eq!(p.rate, 1.0);
    assert_eq!(p.synced_via, None);
    assert_eq!(p.confidence_z, None);
    assert_eq!(p.drift_status, DriftStatus::TooShort);
    assert!(p.drift.is_empty());
    // The next camera is the reference, and the silent one does not move it.
    assert_eq!(placed[1].synced_via, None);
    assert_eq!(placed[1].quality, SyncQuality::Good);
    assert_eq!(placed[1].offset_s, 0.0);
    assert!((placed[2].offset_s - 10.0).abs() < 0.011);
}

#[test]
fn all_inputs_without_audio() {
    let placed = solve(&[input("a", &[]), input("b", &[])]);
    assert_eq!(placed.len(), 2);
    for p in &placed {
        assert_eq!(p.quality, SyncQuality::NoAudio);
        assert_eq!(p.offset_s, 0.0);
    }
}

#[test]
fn single_input() {
    let a = view(&scene(1, 10_000), 0, 10_000, 11, 0.5);
    let placed = solve(&[input("a", &a)]);
    assert_eq!(
        placed,
        [placement("a", 0.0, 1.0, SyncQuality::Good)],
        "a lone camera is the reference"
    );
}

#[test]
fn no_inputs() {
    assert!(solve(&[]).is_empty());
}

#[test]
fn twins_share_a_track() {
    let mut placed = [
        placement("a", 1.5, 1.00005, SyncQuality::Good),
        placement("b", 0.75, 1.0, SyncQuality::Good),
        placement("c", 2.0, 1.0, SyncQuality::Good),
    ];
    let calls = RefCell::new(Vec::new());
    let same = |x: &str, y: &str, lag: i64| {
        calls.borrow_mut().push((x.to_string(), y.to_string(), lag));
        if (x, y) == ("a", "b") {
            0.97
        } else {
            0.1
        }
    };

    let tracks = group_tracks(
        &mut placed,
        &same,
        &|id| format!("loudness of {id}"),
        &|_| 100.0,
    );

    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].id, "a");
    assert_eq!(tracks[0].source_ids, ["a", "b"]);
    assert_eq!(tracks[0].offset_s, 1.5);
    assert_eq!(tracks[0].rate, 1.00005);
    assert_eq!(tracks[0].loudness, "loudness of a");
    assert_eq!(tracks[1].source_ids, ["c"]);
    let track_ids: Vec<&str> = placed.iter().map(|p| p.track_id.as_str()).collect();
    assert_eq!(track_ids, ["a", "a", "c"]);
    // Only leads are compared, at the candidate's lag against them.
    assert_eq!(
        calls.into_inner(),
        [
            ("a".to_string(), "b".to_string(), -75),
            ("a".to_string(), "c".to_string(), 50),
        ]
    );
}

#[test]
fn cameras_without_audio_get_their_own_silent_tracks() {
    let mut placed = [
        placement("x", 0.0, 1.0, SyncQuality::NoAudio),
        placement("a", 0.0, 1.0, SyncQuality::Good),
        placement("y", 0.0, 1.0, SyncQuality::NoAudio),
    ];

    let tracks = group_tracks(
        &mut placed,
        &|a, b, _| panic!("compared {a} with {b}"),
        &|id| {
            assert_eq!(id, "a", "loudness asked for a camera without audio");
            "012".to_string()
        },
        &|id| {
            assert_eq!(id, "a", "duration asked for a camera without audio");
            100.0
        },
    );

    let summary: Vec<(&str, &str)> = tracks
        .iter()
        .map(|t| (t.id.as_str(), t.loudness.as_str()))
        .collect();
    assert_eq!(summary, [("x", ""), ("a", "012"), ("y", "")]);
}

#[test]
fn hand_placed_cameras_never_share_a_track() {
    let mut placed = [
        placement("a", 1.0, 1.0, SyncQuality::Manual),
        placement("b", 1.0, 1.0, SyncQuality::Good),
        placement("c", 1.0, 1.0, SyncQuality::Manual),
        placement("d", 1.0, 1.0, SyncQuality::Low),
    ];

    let tracks = group_tracks(
        &mut placed,
        &|a, b, _| {
            assert_eq!((a, b), ("b", "d"), "compared a hand-placed camera");
            1.0
        },
        &|id| format!("loudness of {id}"),
        &|_| 100.0,
    );

    let members: Vec<_> = tracks.iter().map(|t| &t.source_ids[..]).collect();
    assert_eq!(members, [&["a"][..], &["b", "d"], &["c"]]);
    assert_eq!(tracks[0].loudness, "loudness of a");
}

/// Groups recordings that all carry the same audio, given as id, offset and
/// duration. Returns the members of each track.
fn group_same(spans: &[(&str, f64, f64)]) -> Vec<Vec<String>> {
    let mut placed: Vec<Placement> = spans
        .iter()
        .map(|&(id, offset_s, _)| placement(id, offset_s, 1.0, SyncQuality::Good))
        .collect();
    let duration = |id: &str| spans.iter().find(|s| s.0 == id).unwrap().2;
    let tracks = group_tracks(&mut placed, &|_, _, _| 1.0, &|_| String::new(), &duration);
    for track in &tracks {
        assert_eq!(track.id, track.source_ids[0]);
        for p in &placed {
            assert_eq!(
                track.source_ids.contains(&p.source_id),
                p.track_id == track.id
            );
        }
    }
    tracks.into_iter().map(|t| t.source_ids).collect()
}

#[test]
fn equal_spans_keep_the_first_as_lead() {
    let tracks = group_same(&[("a", 0.5, 100.0), ("b", 0.5, 100.0), ("c", 0.0, 100.8)]);
    assert_eq!(tracks, [["a", "b", "c"]]);
}

#[test]
fn a_longer_recording_takes_over_the_lead() {
    let mut placed = [
        placement("clip", 40.0, 1.0, SyncQuality::Good),
        placement("twin", 40.2, 1.0, SyncQuality::Good),
        // Its rate makes it last 100 s of timeline.
        placement("full", 10.0, 1.5, SyncQuality::Good),
        placement("late", 60.0, 1.0, SyncQuality::Good),
    ];
    let calls = RefCell::new(Vec::new());
    let same = |x: &str, y: &str, lag: i64| {
        calls.borrow_mut().push((x.to_string(), y.to_string(), lag));
        0.95
    };
    let duration = |id: &str| if id == "full" { 150.0 } else { 30.0 };

    let tracks = group_tracks(
        &mut placed,
        &same,
        &|id| format!("loudness of {id}"),
        &duration,
    );

    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].id, "full");
    assert_eq!(tracks[0].source_ids, ["full", "clip", "twin", "late"]);
    assert_eq!((tracks[0].offset_s, tracks[0].rate), (10.0, 1.5));
    assert_eq!(tracks[0].loudness, "loudness of full");
    assert!(placed.iter().all(|p| p.track_id == "full"));
    let call = |x: &str, y: &str, lag| (x.to_string(), y.to_string(), lag);
    assert_eq!(
        calls.into_inner(),
        [
            call("clip", "twin", 20),
            call("clip", "full", -3_000),
            call("full", "late", 5_000),
        ]
    );
}

#[test]
fn partly_overlapping_twins_stay_separate() {
    let tracks = group_same(&[("a", 0.0, 90.0), ("b", 20.0, 90.0)]);
    assert_eq!(tracks, [["a"], ["b"]]);
}

#[test]
fn a_lead_may_miss_up_to_a_second_at_each_end() {
    // All but the last overrun the lead at one end only.
    for (start, end, grouped) in [
        (9.1, 50.0, true),
        (8.9, 50.0, false),
        (50.0, 110.9, true),
        (50.0, 111.1, false),
        (9.1, 110.9, true),
    ] {
        let tracks = group_same(&[("a", 10.0, 100.0), ("b", start, end - start)]);
        let expected: &[&[&str]] = if grouped {
            &[&["a", "b"]]
        } else {
            &[&["a"], &["b"]]
        };
        assert_eq!(tracks, expected, "{start} to {end}");
    }
}
