use plainview_core::envelope::{envelope, frame_rms, loudness_strip};
use plainview_core::{HOP, SR};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

/// Seeded white noise, uniform in `-amp..=amp`.
fn noise(seed: u64, len: usize, amp: i16) -> Vec<i16> {
    let mut rng = StdRng::seed_from_u64(seed);
    (0..len).map(|_| rng.random_range(-amp..=amp)).collect()
}

fn seconds(n: usize) -> usize {
    n * SR as usize
}

fn mean(v: &[f32]) -> f64 {
    v.iter().map(|&x| f64::from(x)).sum::<f64>() / v.len() as f64
}

fn std(v: &[f32]) -> f64 {
    let m = mean(v);
    let var = v.iter().map(|&x| (f64::from(x) - m).powi(2)).sum::<f64>() / v.len() as f64;
    var.sqrt()
}

#[test]
fn frame_rms_of_constant() {
    assert_eq!(frame_rms(&[1000; 480], 160), vec![1000.0; 3]);
}

#[test]
fn frame_rms_drops_partial_frame() {
    assert_eq!(frame_rms(&[5; 170], 160).len(), 1);
}

#[test]
fn frame_rms_handles_full_scale() {
    assert_eq!(
        frame_rms(&vec![i16::MIN; seconds(1)], seconds(1)),
        vec![32768.0]
    );
}

#[test]
fn envelope_is_standardised() {
    let mut x = noise(1, seconds(60), 500);
    x[seconds(20)..seconds(25)].copy_from_slice(&noise(2, seconds(5), 20_000));
    let e = envelope(&x);
    assert_eq!(e.len(), x.len() / 160);
    assert!(mean(&e).abs() < 1e-3);
    assert!((std(&e) - 1.0).abs() < 1e-3);
}

/// The running-sum average must agree with the direct definition: a window of
/// frames `i - 100 ..= i + 99`, clamped to the nearest edge.
#[test]
fn envelope_removes_a_centred_200_frame_average() {
    // Lengths shorter than, around and longer than the window.
    for frames in [1, 7, 199, 200, 201, 1000] {
        // A different level in each frame, so misaligned windows show up.
        let mut x = noise(3, frames * HOP, 10_000);
        for (i, frame) in x.chunks_mut(HOP).enumerate() {
            let divisor = 1 + (i % 37) as i16 * 3;
            frame.iter_mut().for_each(|s| *s /= divisor);
        }

        let log: Vec<f64> = frame_rms(&x, HOP)
            .iter()
            .map(|&r| (f64::from(r) + 1.0).log10())
            .collect();
        let last = frames as isize - 1;
        let flat: Vec<f32> = (0..frames as isize)
            .map(|i| {
                let window: f64 = (i - 100..=i + 99)
                    .map(|j| log[j.clamp(0, last) as usize])
                    .sum();
                (log[i as usize] - window / 200.0) as f32
            })
            .collect();
        let (m, s) = (mean(&flat), std(&flat));

        let e = envelope(&x);
        assert_eq!(e.len(), frames);
        for (i, (&got, &f)) in e.iter().zip(&flat).enumerate() {
            let want = (f64::from(f) - m) / (s + 1e-9);
            assert!(
                (f64::from(got) - want).abs() < 1e-4,
                "frames={frames} i={i}: {got} != {want}"
            );
        }
    }
}

#[test]
fn envelope_of_silence_is_finite() {
    assert!(envelope(&[0; 16000]).iter().all(|v| v.is_finite()));
}

#[test]
fn loudness_strip_one_digit_per_second() {
    let mut x = noise(4, seconds(5), 100);
    x.extend(noise(5, seconds(5), 20_000));
    let s = loudness_strip(&x);
    assert_eq!(s.len(), 10);
    assert!(s[..5] < s[5..]);
    assert!(s.bytes().all(|b| b.is_ascii_digit()));
}

#[test]
fn loudness_strip_of_silence_is_all_zeros() {
    assert_eq!(loudness_strip(&vec![0; seconds(3)]), "000");
}

#[test]
fn empty_input() {
    assert!(envelope(&[]).is_empty());
    assert_eq!(loudness_strip(&[]), "");
}

#[test]
fn input_shorter_than_one_frame_is_empty() {
    assert!(envelope(&[1; HOP - 1]).is_empty());
    assert_eq!(loudness_strip(&vec![1; seconds(1) - 1]), "");
}
