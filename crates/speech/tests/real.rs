//! The real model on real (generated) speech. Off by default: it needs a
//! model file, and macOS's `say` to make the speech. Run it with
//! `PLAINVIEW_TEST_MODEL=<file> cargo test -p plainview-speech --release -- --ignored`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use plainview_core::transcript::Transcriber;
use plainview_core::wav;
use plainview_speech::Whisper;

/// Four sentences with pauses between them, some long: the model's own
/// times drift after a pause, which is what the aligned times are for.
const SAID: &str = "Good evening. Please keep your hands where I can see them. \
    [[slnc 2500]] Step out of the vehicle for me, please. \
    [[slnc 4000]] I am going to ask you a few questions. \
    [[slnc 3000]] Wait here while I check your documents.";

/// Where sound starts again after each silence of a fifth of a second or
/// more, in seconds, by ffmpeg's own measure.
fn onsets(wav_path: &std::path::Path) -> Vec<f64> {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-i"])
        .arg(wav_path)
        .args(["-af", "silencedetect=noise=-40dB:d=0.2", "-f", "null", "-"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter_map(|l| l.split("silence_end: ").nth(1))
        .filter_map(|rest| rest.split_whitespace().next()?.parse().ok())
        .collect()
}

#[test]
#[ignore]
fn generated_speech_comes_back_as_the_words_said_at_about_the_right_times() {
    let model = PathBuf::from(std::env::var("PLAINVIEW_TEST_MODEL").expect("PLAINVIEW_TEST_MODEL"));
    let dir = tempfile::tempdir().unwrap();
    let spoken = dir.path().join("spoken.aiff");
    let wav_path = dir.path().join("spoken.wav");
    let ran = |c: &mut Command| assert!(c.status().unwrap().success(), "{c:?}");
    ran(Command::new("say").arg("-o").arg(&spoken).arg(SAID));
    // Two seconds of silence first, so that times are not all near zero.
    ran(Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&spoken)
        .args(["-af", "adelay=2000:all=1", "-ar", "16000", "-ac", "1"])
        .args(["-c:a", "pcm_s16le"])
        .arg(&wav_path));
    let samples = wav::read(&wav_path).unwrap();
    let length_s = samples.len() as f64 / 16_000.0;

    let mut whisper = Whisper::load(&model).unwrap();
    let heard = whisper
        .hear(&samples, None, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(heard.language, "en");

    let words: Vec<_> = heard.segments.iter().flat_map(|s| &s.words).collect();
    let plain = |w: &str| w.to_lowercase().replace(|c: char| !c.is_alphanumeric(), "");
    let text: Vec<String> = words.iter().map(|w| plain(&w.text)).collect();
    for expected in ["evening", "hands", "vehicle", "questions", "documents"] {
        assert!(
            text.contains(&expected.to_string()),
            "{expected} not in {text:?}"
        );
    }
    assert!(words.windows(2).all(|w| w[0].end_s <= w[1].start_s + 1e-9));
    assert!(words
        .iter()
        .all(|w| w.end_s >= w.start_s && (0.0..=1.0).contains(&w.p)));
    assert!(words.last().unwrap().end_s <= length_s + 0.01);
    assert!(heard.segments.iter().all(|s| s.confidence > 0.3));

    // The word that follows each pause is placed where the sound starts
    // again, to within half a second.
    let onsets = onsets(&wav_path);
    for word in ["good", "step", "am", "wait"] {
        let said = words[text.iter().position(|t| t == word).expect(word)];
        let nearest = onsets
            .iter()
            .copied()
            .min_by(|a, b| {
                (a - said.start_s)
                    .abs()
                    .total_cmp(&(b - said.start_s).abs())
            })
            .unwrap();
        println!(
            "{word}: {:.2} to {:.2}, sound from {nearest:.2}",
            said.start_s, said.end_s
        );
        assert!(
            (said.start_s - nearest).abs() < 0.5,
            "{word} at {}",
            said.start_s
        );
    }
}
