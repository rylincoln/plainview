use std::fs;
use std::path::Path;

use plainview_core::case::{Case, Quote};
use plainview_core::review::{
    asides, forget, lines_of, merge, put_back, quote_of, quoted as quoted_all, set_speaker,
    set_text, split, weigh, Kept, Left, Line, Reviewed,
};
use plainview_core::transcript::{Segment, Transcript, Word};
use plainview_core::Error;
use tempfile::{tempdir, TempDir};

/// A segment of the given words, one a second from `from_s`, each lasting
/// half a second.
fn segment(from_s: usize, words: &[&str], confidence: f32) -> Segment {
    Segment {
        start_s: from_s as f64,
        end_s: (from_s + words.len()) as f64,
        text: words.join(" "),
        confidence,
        words: words
            .iter()
            .enumerate()
            .map(|(i, text)| Word {
                text: text.to_string(),
                start_s: (from_s + i) as f64,
                end_s: (from_s + i) as f64 + 0.5,
                p: confidence,
            })
            .collect(),
    }
}

fn machine(segments: Vec<Segment>) -> Transcript {
    Transcript {
        schema_version: 1,
        source_id: "cam".to_string(),
        sha256: "a".repeat(64),
        model: "fake".to_string(),
        language: "en".to_string(),
        made: "2026-01-01T00:00:00Z".to_string(),
        done_samples: 0,
        complete: false,
        segments,
    }
}

/// Words 0-2, 3-4 (unsure) and 5-9.
fn three_lines() -> Transcript {
    machine(vec![
        segment(0, &["stop", "the", "car."], 0.9),
        segment(10, &["what", "for?"], 0.4),
        segment(20, &["licence", "and", "papers", "please", "now."], 0.9),
    ])
}

/// A case with two speakers and the given machine transcript for `cam`.
fn case_with(transcript: &Transcript) -> TempDir {
    let dir = tempdir().unwrap();
    let mut case = Case::create(dir.path(), "Test case").unwrap();
    case.add_speaker("Officer").unwrap();
    case.add_speaker("Driver").unwrap();
    case.save(dir.path()).unwrap();
    transcript.save(dir.path()).unwrap();
    dir
}

fn texts(lines: &[Line]) -> Vec<&str> {
    lines.iter().map(|l| l.text.as_str()).collect()
}

fn stored(dir: &Path) -> Option<Reviewed> {
    Reviewed::open(dir, "cam").unwrap()
}

/// What one quote says now.
fn quoted(dir: &Path, quote: &Quote) -> plainview_core::Result<(String, bool)> {
    Ok(quoted_all(dir, &[quote])?.remove(0))
}

fn bad<T: std::fmt::Debug>(result: plainview_core::Result<T>) {
    assert!(matches!(result, Err(Error::BadCase(_))), "{result:?}");
}

#[test]
fn an_untouched_transcript_shows_as_the_machine_made_it() {
    let dir = case_with(&three_lines());
    let lines = lines_of(dir.path(), "cam").unwrap();
    assert_eq!(
        texts(&lines),
        [
            "stop the car.",
            "what for?",
            "licence and papers please now."
        ]
    );
    assert_eq!(
        lines.iter().map(|l| (l.first, l.end)).collect::<Vec<_>>(),
        [(0, 3), (3, 5), (5, 10)]
    );
    assert_eq!((lines[1].start_s, lines[1].end_s), (10.0, 12.0));
    assert_eq!(lines[1].words, ["what", "for?"]);
    assert_eq!(
        lines.iter().map(|l| l.low).collect::<Vec<_>>(),
        [false, true, false]
    );
    assert!(lines.iter().all(|l| !l.edited && l.speaker.is_none()));
    assert!(stored(dir.path()).is_none());
    assert!(lines_of(dir.path(), "other").unwrap().is_empty());
}

#[test]
fn a_correction_is_kept_apart_and_can_be_put_back() {
    let dir = case_with(&three_lines());
    let lines = set_text(dir.path(), "cam", 3, Some("  What   is this for? ")).unwrap();
    assert_eq!(lines[1].text, "What is this for?");
    assert_eq!(lines[1].machine_text, "what for?");
    assert_eq!(lines[1].words, ["What", "is", "this", "for?"]);
    assert!(lines[1].edited);
    // Corrected, so no longer marked as unsure.
    assert!(!lines[1].low);
    assert_eq!(lines, lines_of(dir.path(), "cam").unwrap());
    // The machine's file is as it was.
    assert_eq!(
        Transcript::open(dir.path(), "cam").unwrap().unwrap(),
        three_lines()
    );
    assert_eq!(
        stored(dir.path()).unwrap().lines,
        [Kept {
            first: 3,
            end: 5,
            text: Some("What is this for?".to_string()),
            speaker: None,
            heard: Some("what for?".to_string()),
            heard_s: Some(10.0),
        }]
    );

    // Put back three ways: asked for, emptied, and typed as the machine had it.
    for text in [None, Some("  "), Some("what  for?")] {
        set_text(dir.path(), "cam", 3, Some("Why?")).unwrap();
        let lines = set_text(dir.path(), "cam", 3, text).unwrap();
        assert_eq!(lines[1].text, "what for?");
        assert!(!lines[1].edited && lines[1].low);
        assert!(stored(dir.path()).is_none());
    }
    bad(set_text(dir.path(), "cam", 4, Some("x")));
    bad(set_text(dir.path(), "none", 0, Some("x")));
}

#[test]
fn lines_are_labelled_several_at_once() {
    let dir = case_with(&three_lines());
    let lines = set_speaker(dir.path(), "cam", &[0, 5], Some("s1")).unwrap();
    assert_eq!(
        lines
            .iter()
            .map(|l| l.speaker.as_deref())
            .collect::<Vec<_>>(),
        [Some("s1"), None, Some("s1")]
    );
    let lines = set_speaker(dir.path(), "cam", &[0], None).unwrap();
    assert_eq!(lines[0].speaker, None);
    assert_eq!(stored(dir.path()).unwrap().lines.len(), 1);

    // Nobody the case does not know, and nothing is changed by trying.
    bad(set_speaker(dir.path(), "cam", &[0], Some("s9")));
    bad(set_speaker(dir.path(), "cam", &[0, 1], Some("s2")));
    assert_eq!(lines_of(dir.path(), "cam").unwrap()[0].speaker, None);
}

#[test]
fn a_removed_speaker_leaves_lines_unlabelled() {
    let dir = case_with(&three_lines());
    set_speaker(dir.path(), "cam", &[0], Some("s2")).unwrap();
    let mut case = Case::open(dir.path()).unwrap();
    case.remove_speaker("s2");
    case.save(dir.path()).unwrap();
    assert_eq!(lines_of(dir.path(), "cam").unwrap()[0].speaker, None);
}

#[test]
fn a_line_is_split_at_a_word_and_each_half_has_its_own_times() {
    let dir = case_with(&three_lines());
    set_speaker(dir.path(), "cam", &[5], Some("s1")).unwrap();
    let lines = split(dir.path(), "cam", 5, 3).unwrap();
    assert_eq!(texts(&lines)[2..], ["licence and papers", "please now."]);
    assert_eq!((lines[2].first, lines[2].end), (5, 8));
    assert_eq!((lines[3].first, lines[3].end), (8, 10));
    // The first half ends with its last word; the second ends with the segment.
    assert_eq!((lines[2].start_s, lines[2].end_s), (20.0, 22.5));
    assert_eq!((lines[3].start_s, lines[3].end_s), (23.0, 25.0));
    assert_eq!(lines[3].speaker.as_deref(), Some("s1"));
    assert!(!lines[2].edited && !lines[3].edited);

    bad(split(dir.path(), "cam", 5, 0));
    bad(split(dir.path(), "cam", 5, 3));
    bad(split(dir.path(), "cam", 6, 1));
    // One word cannot be split.
    split(dir.path(), "cam", 3, 1).unwrap();
    bad(split(dir.path(), "cam", 3, 1));
}

#[test]
fn a_rewritten_line_is_split_at_the_nearest_timed_word() {
    let dir = case_with(&three_lines());
    // Ten shown words over five timed ones.
    set_text(
        dir.path(),
        "cam",
        5,
        Some("your licence and your papers if you please right now"),
    )
    .unwrap();
    let lines = split(dir.path(), "cam", 5, 5).unwrap();
    assert_eq!(
        texts(&lines)[2..],
        ["your licence and your papers", "if you please right now"]
    );
    // Half way through the text is word 2.5 of 5, taken as 3.
    assert_eq!((lines[2].first, lines[2].end), (5, 8));
    assert!(lines[2].edited && lines[3].edited);

    // One shown word left of the cut still gets a timed word of its own.
    let lines = split(dir.path(), "cam", 8, 4).unwrap();
    assert_eq!(texts(&lines)[3..], ["if you please right", "now"]);
    assert_eq!((lines[3].first, lines[4].first), (8, 9));

    // A single shown word over two timed ones has nowhere to be cut.
    let dir = case_with(&three_lines());
    set_text(dir.path(), "cam", 3, Some("Why?")).unwrap();
    bad(split(dir.path(), "cam", 3, 1));
    // Fewer shown words than timed: the cut stays inside the line.
    set_text(dir.path(), "cam", 5, Some("papers now")).unwrap();
    let lines = split(dir.path(), "cam", 5, 1).unwrap();
    assert_eq!((lines[2].first, lines[2].end, lines[3].end), (5, 8, 10));
}

#[test]
fn a_line_is_joined_to_the_next() {
    let dir = case_with(&three_lines());
    set_speaker(dir.path(), "cam", &[3], Some("s2")).unwrap();
    let lines = merge(dir.path(), "cam", 0).unwrap();
    assert_eq!(
        texts(&lines),
        ["stop the car. what for?", "licence and papers please now."]
    );
    assert_eq!((lines[0].first, lines[0].end), (0, 5));
    assert_eq!((lines[0].start_s, lines[0].end_s), (0.0, 12.0));
    assert!(!lines[0].edited);
    // The second line's speaker, as the first had none; unsure as part of it was.
    assert_eq!(lines[0].speaker.as_deref(), Some("s2"));
    assert!(lines[0].low);
    bad(merge(dir.path(), "cam", 5));

    // A corrected half makes the whole the reviewer's.
    set_text(dir.path(), "cam", 5, Some("Licence, please.")).unwrap();
    let lines = merge(dir.path(), "cam", 0).unwrap();
    assert_eq!(texts(&lines), ["stop the car. what for? Licence, please."]);
    assert!(lines[0].edited);
    assert_eq!(
        lines[0].machine_text,
        "stop the car. what for? licence and papers please now."
    );
}

#[test]
fn splitting_and_joining_undo_each_other() {
    let dir = case_with(&three_lines());
    split(dir.path(), "cam", 5, 2).unwrap();
    assert!(stored(dir.path()).is_some());
    let lines = merge(dir.path(), "cam", 5).unwrap();
    assert_eq!(lines, lines_of(dir.path(), "cam").unwrap());
    assert_eq!(lines.len(), 3);
    assert!(stored(dir.path()).is_none());

    merge(dir.path(), "cam", 0).unwrap();
    let lines = split(dir.path(), "cam", 0, 3).unwrap();
    assert_eq!(texts(&lines)[..2], ["stop the car.", "what for?"]);
    assert!(stored(dir.path()).is_none());
}

#[test]
fn words_are_joined_without_spaces_where_the_language_has_none() {
    let mut transcript = machine(vec![segment(0, &["一", "二", "三"], 0.9)]);
    transcript.segments[0].text = "一二三".to_string();
    transcript.language = "zh".to_string();
    let dir = case_with(&transcript);
    let lines = split(dir.path(), "cam", 0, 1).unwrap();
    assert_eq!(texts(&lines), ["一", "二三"]);
}

#[test]
fn an_edit_stays_put_while_the_transcript_grows() {
    let mut transcript = machine(vec![segment(0, &["stop", "the", "car."], 0.9)]);
    let dir = case_with(&transcript);
    set_text(dir.path(), "cam", 0, Some("Stop the car!")).unwrap();

    transcript
        .segments
        .push(segment(10, &["what", "for?"], 0.9));
    transcript.save(dir.path()).unwrap();
    let lines = set_speaker(dir.path(), "cam", &[3], Some("s2")).unwrap();
    assert_eq!(texts(&lines), ["Stop the car!", "what for?"]);
    assert_eq!(lines[1].speaker.as_deref(), Some("s2"));
}

#[test]
fn a_reviewed_file_that_does_not_fit_is_refused_and_left_alone() {
    let dir = case_with(&three_lines());
    set_speaker(dir.path(), "cam", &[3], Some("s1")).unwrap();
    let path = Reviewed::path(dir.path(), "cam");
    let good: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();

    let line = |first: usize, end: usize| serde_json::json!({"first": first, "end": end});
    for lines in [
        // Overlapping.
        vec![line(0, 4), line(3, 5)],
        // Out of order.
        vec![line(3, 5), line(0, 3)],
        // Past the last word.
        vec![line(5, 11)],
        // Empty.
        vec![line(3, 3)],
        // Part of a segment left over on either side.
        vec![line(3, 4)],
        vec![line(1, 3)],
        vec![line(0, 4)],
        vec![serde_json::json!({"first": 0, "end": 3, "text": "  "})],
    ] {
        let mut json = good.clone();
        json["lines"] = serde_json::Value::Array(lines);
        let written = serde_json::to_vec(&json).unwrap();
        fs::write(&path, &written).unwrap();
        bad(lines_of(dir.path(), "cam"));
        bad(set_text(dir.path(), "cam", 5, Some("x")));
        assert_eq!(fs::read(&path).unwrap(), written);
    }

    let mut json = good.clone();
    json["schema_version"] = serde_json::json!(2);
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    bad(lines_of(dir.path(), "cam"));
}

fn set_aside_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir.join("transcripts").join("reviewed"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".set-aside.json"))
        .collect();
    names.sort();
    names
}

#[test]
fn work_on_a_transcript_that_was_made_again_is_set_aside_not_deleted() {
    let dir = case_with(&three_lines());
    set_text(dir.path(), "cam", 0, Some("Stop!")).unwrap();

    // Made again with another model: other words, perhaps.
    let mut again = machine(vec![segment(0, &["stopped", "a", "cart."], 0.9)]);
    again.model = "other".to_string();
    again.save(dir.path()).unwrap();
    // Reading passes over the old work and moves nothing.
    assert_eq!(
        texts(&lines_of(dir.path(), "cam").unwrap()),
        ["stopped a cart."]
    );
    assert!(set_aside_files(dir.path()).is_empty());

    // The next change sets it aside and starts afresh.
    let lines = set_text(dir.path(), "cam", 0, Some("Stopped a cart?")).unwrap();
    assert_eq!(texts(&lines), ["Stopped a cart?"]);
    assert_eq!(stored(dir.path()).unwrap().model, "other");
    let aside = set_aside_files(dir.path());
    assert_eq!(aside.len(), 1);
    assert!(aside[0].starts_with("cam.") && !aside[0].contains(':'));

    // Forgetting the transcript sets this work aside too, under another name.
    forget(dir.path(), "cam").unwrap();
    assert!(Transcript::open(dir.path(), "cam").unwrap().is_none());
    assert!(stored(dir.path()).is_none());
    assert_eq!(set_aside_files(dir.path()).len(), 2);
    forget(dir.path(), "cam").unwrap();
}

#[test]
fn a_quote_follows_what_is_done_to_its_line_afterwards() {
    let dir = case_with(&three_lines());
    let quote = quote_of(dir.path(), "cam", 5).unwrap();
    assert_eq!((quote.first, quote.end), (5, 10));
    assert_eq!(quote.heard, "licence and papers please now.");
    assert_eq!(quote.text, quote.heard);
    assert_eq!(
        quoted(dir.path(), &quote).unwrap(),
        (quote.text.clone(), false)
    );
    bad(quote_of(dir.path(), "cam", 6));
    bad(quote_of(dir.path(), "none", 0));

    // Corrected after it was flagged.
    set_text(
        dir.path(),
        "cam",
        5,
        Some("Licence and papers, please. Now."),
    )
    .unwrap();
    assert_eq!(
        quoted(dir.path(), &quote).unwrap(),
        ("Licence and papers, please. Now.".to_string(), true)
    );
    // Split: both halves are still what was flagged.
    split(dir.path(), "cam", 5, 4).unwrap();
    assert_eq!(
        quoted(dir.path(), &quote).unwrap().0,
        "Licence and papers, please. Now."
    );
    // Joined to the line before: the whole line it is now part of.
    set_text(dir.path(), "cam", 5, None).unwrap();
    merge(dir.path(), "cam", 3).unwrap();
    assert_eq!(
        quoted(dir.path(), &quote).unwrap().0,
        "what for? licence and papers please Now."
    );
}

#[test]
fn a_quote_keeps_its_own_words_when_the_transcript_is_made_again() {
    let dir = case_with(&three_lines());
    set_text(dir.path(), "cam", 3, Some("What is this for?")).unwrap();
    let quote = quote_of(dir.path(), "cam", 3).unwrap();
    assert_eq!(quote.text, "What is this for?");
    assert_eq!(quote.heard, "what for?");

    // Other words in the same places.
    machine(vec![segment(0, &["a", "b", "c", "d", "e", "f"], 0.9)])
        .save(dir.path())
        .unwrap();
    assert_eq!(
        quoted(dir.path(), &quote).unwrap(),
        ("What is this for?".to_string(), false)
    );
    // Fewer words than the quote points at.
    machine(vec![segment(0, &["a"], 0.9)])
        .save(dir.path())
        .unwrap();
    assert_eq!(quoted(dir.path(), &quote).unwrap().0, "What is this for?");
    // No transcript at all.
    forget(dir.path(), "cam").unwrap();
    assert_eq!(quoted(dir.path(), &quote).unwrap().0, "What is this for?");
}

/// The id of the case's first speaker.
fn officer(dir: &Path) -> String {
    Case::open(dir).unwrap().speakers[0].id.clone()
}

#[test]
fn set_aside_work_goes_back_on_a_transcript_made_again_the_same() {
    let dir = case_with(&three_lines());
    set_text(dir.path(), "cam", 3, Some("What is this for?")).unwrap();
    set_speaker(dir.path(), "cam", &[0], Some(&officer(dir.path()))).unwrap();
    split(dir.path(), "cam", 5, 2).unwrap();
    let before = lines_of(dir.path(), "cam").unwrap();
    assert!(asides(dir.path(), "cam").unwrap().is_empty());

    forget(dir.path(), "cam").unwrap();
    three_lines().save(dir.path()).unwrap();
    assert_eq!(lines_of(dir.path(), "cam").unwrap().len(), 3);
    let listed = asides(dir.path(), "cam").unwrap();
    assert_eq!(listed.len(), 1);
    // The split halves are shape only: two lines are work.
    assert_eq!(listed[0].lines, 2);
    assert_eq!(listed[0].when.len(), "2026-01-02T03:04:05Z".len());

    let weighed = weigh(dir.path(), "cam", &listed[0].name).unwrap();
    assert_eq!((weighed.fits, weighed.unchecked), (2, 0));
    assert!(weighed.left.is_empty() && !weighed.replaces);
    // Weighing writes nothing.
    assert!(stored(dir.path()).is_none());

    let (done, lines) = put_back(dir.path(), "cam", &listed[0].name).unwrap();
    assert_eq!(done, weighed);
    assert_eq!(lines, before);
    assert_eq!(lines_of(dir.path(), "cam").unwrap(), before);
    // All of it is back, so it is no longer offered, and the file is kept.
    assert!(asides(dir.path(), "cam").unwrap().is_empty());
    let kept = fs::read_dir(dir.path().join("transcripts").join("reviewed"))
        .unwrap()
        .filter(|e| {
            let name = e.as_ref().unwrap().file_name();
            name.to_string_lossy().ends_with(".put-back.json")
        })
        .count();
    assert_eq!(kept, 1);
}

#[test]
fn a_line_goes_back_only_where_its_words_still_stand() {
    let dir = case_with(&three_lines());
    let officer = officer(dir.path());
    set_text(dir.path(), "cam", 0, Some("Stop the car!")).unwrap();
    set_text(dir.path(), "cam", 3, Some("What is this for?")).unwrap();
    set_speaker(dir.path(), "cam", &[5], Some(&officer)).unwrap();
    forget(dir.path(), "cam").unwrap();

    // Made again by another model: a word more at the start, the first line
    // heard differently, and the last two lines run together.
    let mut run_together = segment(10, &["what", "for?"], 0.9);
    let last = segment(20, &["licence", "and", "papers", "please", "now."], 0.9);
    run_together.text = format!("{} {}", run_together.text, last.text);
    run_together.end_s = last.end_s;
    run_together.words.extend(last.words);
    let mut again = machine(vec![
        segment(0, &["hey", "stopped", "a", "cart."], 0.9),
        run_together,
    ]);
    again.model = "other".to_string();
    again.save(dir.path()).unwrap();

    let name = asides(dir.path(), "cam").unwrap()[0].name.clone();
    let (weighed, lines) = put_back(dir.path(), "cam", &name).unwrap();
    assert_eq!((weighed.fits, weighed.unchecked), (2, 0));
    assert_eq!(
        weighed.left,
        [Left {
            text: Some("Stop the car!".to_string()),
            speaker: None,
            heard: Some("stop the car.".to_string()),
        }]
    );
    assert_eq!(
        texts(&lines),
        [
            "hey stopped a cart.",
            "What is this for?",
            "licence and papers please now."
        ]
    );
    assert_eq!(
        lines.iter().map(|l| (l.first, l.end)).collect::<Vec<_>>(),
        [(0, 4), (4, 6), (6, 11)]
    );
    assert_eq!(lines[2].speaker.as_deref(), Some(officer.as_str()));
    assert_eq!(lines_of(dir.path(), "cam").unwrap(), lines);
    assert_eq!(stored(dir.path()).unwrap().model, "other");
    // Something is left to do by hand, so the file is still offered.
    assert_eq!(asides(dir.path(), "cam").unwrap()[0].name, name);
}

#[test]
fn the_same_words_said_at_another_time_are_another_line() {
    let said = |first: &str, second: &str| {
        machine(vec![
            segment(0, &[first], 0.9),
            segment(10, &[second], 0.9),
            segment(20, &["no."], 0.9),
            segment(100, &["yes."], 0.9),
        ])
    };
    let dir = case_with(&said("well.", "yes."));
    set_text(dir.path(), "cam", 1, Some("Yes, sir.")).unwrap();
    set_text(dir.path(), "cam", 2, Some("No!")).unwrap();
    forget(dir.path(), "cam").unwrap();
    let name = asides(dir.path(), "cam").unwrap()[0].name.clone();

    // Heard again at the same moment, a word further along: both are found,
    // and the "yes." said long afterwards is not mistaken for the first.
    let mut moved = said("well.", "yes.");
    moved.segments.insert(0, segment(0, &["oh."], 0.9));
    moved.save(dir.path()).unwrap();
    let (weighed, lines) = put_back(dir.path(), "cam", &name).unwrap();
    assert_eq!((weighed.fits, weighed.left.len()), (2, 0));
    assert_eq!(texts(&lines), ["oh.", "well.", "Yes, sir.", "No!", "yes."]);
    forget(dir.path(), "cam").unwrap();
    let name = asides(dir.path(), "cam").unwrap()[0].name.clone();

    // The first "yes." is now heard as something else. The correction does
    // not go to the other "yes.", though it is the only one left.
    said("well.", "guess.").save(dir.path()).unwrap();
    let weighed = weigh(dir.path(), "cam", &name).unwrap();
    assert_eq!(weighed.fits, 1);
    assert_eq!(weighed.left[0].text.as_deref(), Some("Yes, sir."));

    // Nor does a word in the same place in the list count, said at another
    // time: here the word that was second is said a minute later.
    let mut later = said("well.", "yes.");
    later.segments[1] = segment(70, &["yes."], 0.9);
    later.save(dir.path()).unwrap();
    assert_eq!(weigh(dir.path(), "cam", &name).unwrap().fits, 1);
}

#[test]
fn lines_only_split_or_joined_are_set_aside_and_offered_like_any_others() {
    let dir = case_with(&three_lines());
    set_text(dir.path(), "cam", 0, Some("First go.")).unwrap();
    forget(dir.path(), "cam").unwrap();
    three_lines().save(dir.path()).unwrap();
    split(dir.path(), "cam", 5, 2).unwrap();
    let shaped = lines_of(dir.path(), "cam").unwrap();

    let first = asides(dir.path(), "cam").unwrap()[0].name.clone();
    put_back(dir.path(), "cam", &first).unwrap();
    assert_eq!(lines_of(dir.path(), "cam").unwrap().len(), 3);

    // The split is offered in its turn, and goes back.
    let listed = asides(dir.path(), "cam").unwrap();
    assert_eq!((listed.len(), listed[0].lines), (1, 0));
    let weighed = weigh(dir.path(), "cam", &listed[0].name).unwrap();
    assert_eq!((weighed.fits, weighed.shaped), (0, 2));
    let (_, lines) = put_back(dir.path(), "cam", &listed[0].name).unwrap();
    assert_eq!(lines, shaped);
}

#[test]
fn work_saved_without_its_words_goes_back_only_by_its_place_on_the_same_transcript() {
    let dir = case_with(&three_lines());
    set_text(dir.path(), "cam", 3, Some("What is this for?")).unwrap();
    // As a file written before the machine's words were kept with a line.
    let mut old = stored(dir.path()).unwrap();
    (old.lines[0].heard, old.lines[0].heard_s) = (None, None);
    old.save(dir.path()).unwrap();
    forget(dir.path(), "cam").unwrap();
    let name = asides(dir.path(), "cam").unwrap()[0].name.clone();

    three_lines().save(dir.path()).unwrap();
    let weighed = weigh(dir.path(), "cam", &name).unwrap();
    assert_eq!((weighed.fits, weighed.unchecked), (1, 1));

    let mut other = three_lines();
    other.model = "other".to_string();
    other.save(dir.path()).unwrap();
    let weighed = weigh(dir.path(), "cam", &name).unwrap();
    assert_eq!((weighed.fits, weighed.left.len()), (0, 1));
    bad(put_back(dir.path(), "cam", &name));
    assert!(stored(dir.path()).is_none());
}

#[test]
fn putting_work_back_sets_the_present_work_aside_in_its_turn() {
    let dir = case_with(&three_lines());
    set_text(dir.path(), "cam", 0, Some("First go.")).unwrap();
    forget(dir.path(), "cam").unwrap();
    three_lines().save(dir.path()).unwrap();
    set_text(dir.path(), "cam", 0, Some("Second go.")).unwrap();

    let first = asides(dir.path(), "cam").unwrap()[0].name.clone();
    assert!(weigh(dir.path(), "cam", &first).unwrap().replaces);
    let (_, lines) = put_back(dir.path(), "cam", &first).unwrap();
    assert_eq!(texts(&lines)[0], "First go.");

    // The second go is now the one offered, and goes back the same way.
    let listed = asides(dir.path(), "cam").unwrap();
    assert_eq!(listed.len(), 1);
    assert_ne!(listed[0].name, first);
    let (_, lines) = put_back(dir.path(), "cam", &listed[0].name).unwrap();
    assert_eq!(texts(&lines)[0], "Second go.");
}

#[test]
fn only_a_sources_own_set_aside_files_can_be_named() {
    let dir = case_with(&three_lines());
    set_text(dir.path(), "cam", 0, Some("Stop!")).unwrap();
    forget(dir.path(), "cam").unwrap();
    three_lines().save(dir.path()).unwrap();
    let name = asides(dir.path(), "cam").unwrap()[0].name.clone();

    for wrong in [
        "cam.json",
        "../reviewed/cam.json",
        "cam.x/../y.set-aside.json",
        "cam..set-aside.json",
        "other.20260101T000000Z.set-aside.json",
        "cam.20260101T000000Z.set-aside.json",
    ] {
        bad(weigh(dir.path(), "cam", wrong));
        bad(put_back(dir.path(), "cam", wrong));
    }
    // Another source cannot take this one's file.
    bad(weigh(dir.path(), "ca", &name));
    assert!(asides(dir.path(), "other").unwrap().is_empty());
    assert!(weigh(dir.path(), "cam", &name).is_ok());
}

#[test]
fn work_in_use_stays_in_use_when_put_back_work_cannot_be_saved() {
    let dir = case_with(&three_lines());
    set_text(dir.path(), "cam", 0, Some("First go.")).unwrap();
    forget(dir.path(), "cam").unwrap();
    three_lines().save(dir.path()).unwrap();
    set_text(dir.path(), "cam", 0, Some("Second go.")).unwrap();
    let name = asides(dir.path(), "cam").unwrap()[0].name.clone();
    let present = stored(dir.path()).unwrap();

    // Something is in the way of the file the new lines are first written to.
    let reviewed = dir.path().join("transcripts").join("reviewed");
    let blocked = reviewed.join("cam.json.tmp");
    fs::create_dir(&blocked).unwrap();
    fs::write(blocked.join("in the way"), b"x").unwrap();

    assert!(put_back(dir.path(), "cam", &name).is_err());
    assert_eq!(stored(dir.path()).unwrap(), present);
    assert_eq!(
        texts(&lines_of(dir.path(), "cam").unwrap())[0],
        "Second go."
    );
    let listed = asides(dir.path(), "cam").unwrap();
    assert_eq!((listed.len(), listed[0].name.as_str()), (1, name.as_str()));

    // With the way clear it goes back as usual.
    fs::remove_dir_all(&blocked).unwrap();
    let (_, lines) = put_back(dir.path(), "cam", &name).unwrap();
    assert_eq!(texts(&lines)[0], "First go.");
}

#[test]
fn several_quotes_are_answered_in_order_whatever_they_are_from() {
    let dir = case_with(&three_lines());
    let first = quote_of(dir.path(), "cam", 0).unwrap();
    let second = quote_of(dir.path(), "cam", 3).unwrap();
    let mut gone = first.clone();
    gone.source_id = "other".to_string();
    gone.text = "kept with the flag".to_string();
    set_text(dir.path(), "cam", 3, Some("What is this for?")).unwrap();

    assert_eq!(
        quoted_all(dir.path(), &[&second, &gone, &first, &second]).unwrap(),
        [
            ("What is this for?".to_string(), true),
            ("kept with the flag".to_string(), false),
            ("stop the car.".to_string(), false),
            ("What is this for?".to_string(), true),
        ]
    );
    assert!(quoted_all(dir.path(), &[]).unwrap().is_empty());
}
