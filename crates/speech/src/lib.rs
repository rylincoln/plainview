//! Speech to words, by whisper.cpp. This is the only crate that links it.

use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use plainview_core::transcript::{Heard, Segment, Transcriber, Word};
use plainview_core::{Error, Result};
use whisper_rs::{
    DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext,
    WhisperContextParameters,
};

/// Languages written without spaces between words. For these every piece the
/// model gives is taken as a word of its own.
const UNSPACED: [&str; 6] = ["zh", "ja", "th", "lo", "my", "yue"];

/// A whisper.cpp model, loaded and ready.
pub struct Whisper {
    name: String,
    context: WhisperContext,
    threads: i32,
}

impl Whisper {
    /// Loads the model file at `path`. Its name is the file's, without the
    /// extension.
    pub fn load(path: &Path) -> Result<Whisper> {
        // whisper.cpp writes its own progress to the terminal unless hooked.
        whisper_rs::install_logging_hooks();
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let context = path
            .to_str()
            .ok_or_else(|| failed("the model's path is not valid text".to_string()))
            .and_then(|p| {
                let mut params = WhisperContextParameters::default();
                if let Some(model_preset) = alignment_for(&name) {
                    params.dtw_parameters = DtwParameters {
                        mode: DtwMode::ModelPreset { model_preset },
                        ..DtwParameters::default()
                    };
                }
                WhisperContext::new_with_params(p, params)
                    .map_err(|e| failed(format!("cannot load {}: {e}", path.display())))
            })?;
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        Ok(Whisper {
            name,
            context,
            // More threads than this gain nothing and slow the rest of the app.
            threads: cores.clamp(1, 8) as i32,
        })
    }
}

/// Which of whisper.cpp's alignment settings fits the model file called
/// `name`; `None` for a model it has none for. With one, the model gives a
/// closer time for each piece of text.
fn alignment_for(name: &str) -> Option<DtwModelPreset> {
    let english_only = name.contains(".en");
    let sizes = [
        ("large-v3-turbo", DtwModelPreset::LargeV3Turbo, None),
        ("large-v3", DtwModelPreset::LargeV3, None),
        ("large-v2", DtwModelPreset::LargeV2, None),
        (
            "medium",
            DtwModelPreset::Medium,
            Some(DtwModelPreset::MediumEn),
        ),
        (
            "small",
            DtwModelPreset::Small,
            Some(DtwModelPreset::SmallEn),
        ),
        ("base", DtwModelPreset::Base, Some(DtwModelPreset::BaseEn)),
        ("tiny", DtwModelPreset::Tiny, Some(DtwModelPreset::TinyEn)),
    ];
    sizes
        .into_iter()
        .find(|(size, ..)| name.contains(size))
        .and_then(|(_, any, english)| if english_only { english } else { Some(any) })
}

/// Tells whisper.cpp whether to give up. `flag` is an [`AtomicBool`].
unsafe extern "C" fn should_stop(flag: *mut c_void) -> bool {
    // SAFETY: see where it is set.
    unsafe { (*(flag as *const AtomicBool)).load(Ordering::Relaxed) }
}

fn failed(detail: String) -> Error {
    Error::ToolFailed {
        tool: "whisper",
        detail,
    }
}

impl Transcriber for Whisper {
    fn model(&self) -> &str {
        &self.name
    }

    fn languages(&mut self, samples: &[i16]) -> Result<Vec<(String, f32)>> {
        let audio: Vec<f32> = samples.iter().map(|&s| f32::from(s) / 32768.0).collect();
        let threads = self.threads as usize;
        let mut state = self
            .context
            .create_state()
            .map_err(|e| failed(e.to_string()))?;
        state
            .pcm_to_mel(&audio, threads)
            .map_err(|e| failed(e.to_string()))?;
        let (_, likelihoods) = state
            .lang_detect(0, threads)
            .map_err(|e| failed(e.to_string()))?;
        Ok(likelihoods
            .into_iter()
            .enumerate()
            .filter(|(_, p)| *p >= 0.01)
            .filter_map(|(id, p)| Some((whisper_rs::get_lang_str(id as i32)?.to_string(), p)))
            .collect())
    }

    fn hear(
        &mut self,
        samples: &[i16],
        language: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<Heard> {
        let audio: Vec<f32> = samples.iter().map(|&s| f32::from(s) / 32768.0).collect();
        let mut params = FullParams::new(SamplingStrategy::BeamSearch {
            beam_size: 5,
            patience: -1.0,
        });
        params.set_n_threads(self.threads);
        params.set_language(Some(language.unwrap_or("auto")));
        params.set_token_timestamps(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        // The bindings' own safe way of setting this hands the model a
        // pointer of the wrong type, so the flag is passed directly.
        // SAFETY: `should_stop` only reads an `AtomicBool` through the
        // pointer, and `cancel` outlives the one call to `full` below, which
        // is the only place the model can call it from.
        unsafe {
            params.set_abort_callback(Some(should_stop));
            params.set_abort_callback_user_data(cancel as *const AtomicBool as *mut c_void);
        }

        let mut state = self
            .context
            .create_state()
            .map_err(|e| failed(e.to_string()))?;
        let outcome = state.full(params, &audio);
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        outcome.map_err(|e| failed(e.to_string()))?;

        let language = match language {
            Some(language) => language.to_string(),
            None => whisper_rs::get_lang_str(state.full_lang_id_from_state())
                .unwrap_or("en")
                .to_string(),
        };
        let spaced = !UNSPACED.contains(&language.as_str());
        let end_of_text = self.context.token_eot();
        let mut segments = Vec::new();
        for segment in state.as_iter() {
            let mut pieces = Vec::new();
            for i in 0..segment.n_tokens() {
                let Some(token) = segment.get_token(i) else {
                    continue;
                };
                // From the end-of-text token up, tokens are marks, not speech.
                if token.token_id() >= end_of_text {
                    continue;
                }
                let data = token.token_data();
                pieces.push(Piece {
                    bytes: token.to_bytes().map(<[u8]>::to_vec).unwrap_or_default(),
                    start_s: data.t0 as f64 / 100.0,
                    end_s: data.t1 as f64 / 100.0,
                    aligned_s: (data.t_dtw >= 0).then(|| data.t_dtw as f64 / 100.0),
                    p: data.p,
                });
            }
            let start_s = segment.start_timestamp() as f64 / 100.0;
            let end_s = segment.end_timestamp() as f64 / 100.0;
            let after_s = segments.last().map_or(0.0, |s: &Segment| s.end_s);
            if let Some(segment) = segment_of(&pieces, (start_s, end_s), after_s, spaced) {
                segments.push(segment);
            }
        }
        Ok(Heard { language, segments })
    }
}

/// One piece of text from the model, usually part of a word.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Its text as bytes; a character may be split between two pieces.
    pub bytes: Vec<u8>,
    pub start_s: f64,
    pub end_s: f64,
    /// A second, closer reading of when it was said, where the model gives one.
    pub aligned_s: Option<f64>,
    pub p: f32,
}

/// The longest a word of `chars` characters is taken to last, in seconds.
fn longest(chars: usize) -> f64 {
    0.2 + 0.08 * chars as f64
}

/// Joins the model's pieces into the words of one segment; `None` if nothing
/// was said. In a language written with spaces a word starts at each piece
/// that begins with one; otherwise each whole character is a word.
///
/// Where the pieces carry aligned times, those are used: each is taken as the
/// moment its piece ends, a word begins where the one before ended (but no
/// longer ago than a word of its length could last, so that a pause is not
/// counted into it), and the segment runs from its first word to its last.
/// `after_s` is where the segment before ended. Otherwise the pieces' own
/// times are used, kept inside `bounds`, the model's times for the segment;
/// these can be seconds out after a pause.
pub fn segment_of(
    pieces: &[Piece],
    bounds: (f64, f64),
    after_s: f64,
    spaced: bool,
) -> Option<Segment> {
    struct Building {
        bytes: Vec<u8>,
        start_s: f64,
        end_s: f64,
        aligned_s: Option<f64>,
        p_sum: f32,
        count: usize,
    }
    let aligned = pieces.iter().all(|p| p.aligned_s.is_some());
    let mut words: Vec<Building> = Vec::new();
    for piece in pieces {
        let continues = words.last().is_some_and(|last| {
            if spaced {
                !piece.bytes.starts_with(b" ")
            } else {
                // A character cut short is finished by the next piece.
                std::str::from_utf8(&last.bytes).is_err()
            }
        });
        // A full stop or comma is timed to the end of the pause after it.
        let spoken = String::from_utf8_lossy(&piece.bytes)
            .chars()
            .any(char::is_alphanumeric);
        if continues {
            let last = words.last_mut().expect("checked above");
            last.bytes.extend_from_slice(&piece.bytes);
            if spoken || std::str::from_utf8(&piece.bytes).is_err() {
                last.end_s = piece.end_s;
                last.aligned_s = piece.aligned_s;
            }
            last.p_sum += piece.p;
            last.count += 1;
        } else {
            words.push(Building {
                bytes: piece.bytes.clone(),
                start_s: piece.start_s,
                end_s: piece.end_s,
                aligned_s: piece.aligned_s,
                p_sum: piece.p,
                count: 1,
            });
        }
    }

    let mut text = String::new();
    let mut out: Vec<Word> = Vec::new();
    for word in words {
        let whole = String::from_utf8_lossy(&word.bytes);
        text.push_str(&whole);
        let trimmed = whole.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (start_s, end_s) = match word.aligned_s.filter(|_| aligned) {
            Some(ends) => {
                let floor = out.last().map_or(after_s, |w: &Word| w.end_s);
                let end_s = ends.max(floor);
                let start_s = floor.max(end_s - longest(trimmed.chars().count()));
                (start_s, end_s)
            }
            None => {
                // Kept in order and inside the segment, whatever the model said.
                let floor = out.last().map_or(bounds.0, |w: &Word| w.start_s);
                let start_s = word.start_s.clamp(floor, bounds.1.max(floor));
                (start_s, word.end_s.clamp(start_s, bounds.1.max(start_s)))
            }
        };
        out.push(Word {
            text: trimmed.to_string(),
            start_s,
            end_s,
            p: word.p_sum / word.count as f32,
        });
    }
    let (first, last) = (out.first()?, out.last()?);
    let (start_s, end_s) = if aligned {
        (first.start_s, last.end_s)
    } else {
        bounds
    };
    let confidence = out.iter().map(|w| w.p).sum::<f32>() / out.len() as f32;
    Some(Segment {
        start_s,
        end_s,
        text: text.trim().to_string(),
        confidence,
        words: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(text: &str, start_s: f64, end_s: f64, p: f32) -> Piece {
        Piece {
            bytes: text.as_bytes().to_vec(),
            start_s,
            end_s,
            aligned_s: None,
            p,
        }
    }

    #[test]
    fn pieces_are_joined_into_words_at_spaces() {
        let pieces = [
            piece(" Lic", 1.0, 1.2, 0.9),
            piece("ence", 1.2, 1.5, 0.7),
            piece(" and", 1.6, 1.8, 1.0),
            piece(" registration", 1.8, 2.6, 0.5),
            piece(".", 2.6, 2.7, 0.9),
        ];
        let s = segment_of(&pieces, (1.0, 3.0), 0.0, true).unwrap();
        assert_eq!(s.text, "Licence and registration.");
        let words: Vec<&str> = s.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(words, ["Licence", "and", "registration."]);
        assert_eq!((s.words[0].start_s, s.words[0].end_s), (1.0, 1.5));
        assert!((s.words[0].p - 0.8).abs() < 1e-6);
        // The full stop adds nothing to the word's time.
        assert_eq!(s.words[2].end_s, 2.6);
        assert!((s.confidence - (0.8 + 1.0 + 0.7) / 3.0).abs() < 1e-6);
    }

    #[test]
    fn times_are_kept_in_order_and_inside_the_segment() {
        let pieces = [
            piece(" one", 4.0, 9.0, 0.9),
            piece(" two", 3.0, 3.5, 0.9),
            piece(" three", 0.5, 12.0, 0.9),
        ];
        let s = segment_of(&pieces, (2.0, 6.0), 0.0, true).unwrap();
        let times: Vec<(f64, f64)> = s.words.iter().map(|w| (w.start_s, w.end_s)).collect();
        assert_eq!(times, [(4.0, 6.0), (4.0, 4.0), (4.0, 6.0)]);
    }

    #[test]
    fn a_character_split_between_pieces_is_put_back_together() {
        let bytes = "停车".as_bytes();
        let pieces = [
            Piece {
                bytes: bytes[..2].to_vec(),
                start_s: 0.0,
                end_s: 0.2,
                aligned_s: None,
                p: 0.9,
            },
            Piece {
                bytes: bytes[2..3].to_vec(),
                start_s: 0.2,
                end_s: 0.4,
                aligned_s: None,
                p: 0.9,
            },
            Piece {
                bytes: bytes[3..].to_vec(),
                start_s: 0.4,
                end_s: 0.8,
                aligned_s: None,
                p: 0.9,
            },
        ];
        let s = segment_of(&pieces, (0.0, 1.0), 0.0, false).unwrap();
        assert_eq!(s.text, "停车");
        let words: Vec<&str> = s.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(words, ["停", "车"]);
        assert_eq!(s.words[0].end_s, 0.4);
    }

    #[test]
    fn aligned_times_are_used_and_a_pause_is_not_counted_into_a_word() {
        let at = |text: &str, aligned_s: f64| Piece {
            aligned_s: Some(aligned_s),
            ..piece(text, 0.0, 0.0, 0.9)
        };
        // After a pause the model's own times ran seconds early; the aligned
        // ones say when each piece ended.
        let pieces = [
            at(" Step", 17.42),
            at(" out", 17.66),
            at(" of", 17.8),
            at(" the", 17.92),
            at(" veh", 18.1),
            at("icle", 18.24),
            at(".", 19.0),
        ];
        let s = segment_of(&pieces, (14.74, 22.0), 14.34, true).unwrap();
        assert_eq!(s.text, "Step out of the vehicle.");
        let step = &s.words[0];
        assert_eq!(step.end_s, 17.42);
        // Four letters cannot have taken the three seconds since the last word.
        assert!((step.start_s - (17.42 - longest(4))).abs() < 1e-9);
        assert_eq!((s.words[1].start_s, s.words[1].end_s), (17.42, 17.66));
        // The full stop does not stretch the word to the end of the pause.
        assert_eq!(s.words[4].text, "vehicle.");
        assert_eq!(s.words[4].end_s, 18.24);
        assert_eq!((s.start_s, s.end_s), (step.start_s, 18.24));
    }

    #[test]
    fn silence_is_no_segment() {
        assert!(segment_of(&[], (0.0, 1.0), 0.0, true).is_none());
        assert!(segment_of(&[piece("  ", 0.0, 1.0, 0.5)], (0.0, 1.0), 0.0, true).is_none());
    }
}
