use std::fs;

use plainview_core::versioned::{read, remove, remove_tmp, save, tmp_of};
use plainview_core::Error;
use serde::{Deserialize, Serialize};
use tempfile::tempdir;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Note {
    schema_version: u32,
    text: String,
    weight: f64,
}

fn note(text: &str) -> Note {
    Note {
        schema_version: 3,
        text: text.to_string(),
        weight: 1.5,
    }
}

fn bad<T: std::fmt::Debug>(result: plainview_core::Result<T>) {
    assert!(matches!(result, Err(Error::BadCase(_))), "{result:?}");
}

#[test]
fn what_is_saved_is_read_back_and_a_missing_file_is_nothing() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("note.json");
    assert_eq!(read::<Note>(&path, 3).unwrap(), None);

    save(&path, &note("first")).unwrap();
    assert_eq!(read(&path, 3).unwrap(), Some(note("first")));
    assert!(fs::read(&path).unwrap().ends_with(b"}\n"));
    // Nothing is left beside it.
    assert!(!tmp_of(&path).exists());
    assert_eq!(tmp_of(&path), dir.path().join("note.json.tmp"));
}

#[test]
fn another_version_or_none_is_refused_before_anything_is_made_of_it() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("note.json");
    save(&path, &note("first")).unwrap();
    bad(read::<Note>(&path, 4));

    // It would parse as a note, but does not say what it is.
    fs::write(&path, r#"{"text": "x", "weight": 1}"#).unwrap();
    bad(read::<Note>(&path, 3));
    fs::write(
        &path,
        r#"{"schema_version": "3", "text": "x", "weight": 1}"#,
    )
    .unwrap();
    bad(read::<Note>(&path, 3));
    // The right version of something else.
    fs::write(&path, r#"{"schema_version": 3, "words": []}"#).unwrap();
    bad(read::<Note>(&path, 3));
    fs::write(&path, "not json").unwrap();
    bad(read::<Note>(&path, 3));
    // A folder where the file should be is trouble with the disk, not the file.
    let folder = dir.path().join("folder.json");
    fs::create_dir(&folder).unwrap();
    assert!(matches!(read::<Note>(&folder, 3), Err(Error::Io { .. })));
}

#[test]
fn a_save_that_was_interrupted_is_not_in_the_way_of_the_next() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("note.json");
    save(&path, &note("first")).unwrap();
    // Half a file, as a crash would leave it.
    fs::write(tmp_of(&path), b"{\"schema_ver").unwrap();
    assert_eq!(read(&path, 3).unwrap(), Some(note("first")));

    save(&path, &note("second")).unwrap();
    assert_eq!(read(&path, 3).unwrap(), Some(note("second")));
    assert!(!tmp_of(&path).exists());
}

#[test]
fn a_value_that_would_not_read_back_is_refused_and_the_old_file_stays() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("note.json");
    save(&path, &note("first")).unwrap();

    let mut broken = note("second");
    broken.weight = f64::NAN;
    bad(save(&path, &broken));
    assert_eq!(read(&path, 3).unwrap(), Some(note("first")));
    assert!(!tmp_of(&path).exists());

    // Nor is the old file lost when the new one cannot be written.
    fs::create_dir(tmp_of(&path)).unwrap();
    fs::write(tmp_of(&path).join("in the way"), b"x").unwrap();
    assert!(matches!(save(&path, &note("third")), Err(Error::Io { .. })));
    assert_eq!(read(&path, 3).unwrap(), Some(note("first")));
}

#[test]
fn removing_takes_the_file_and_what_a_save_left() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("note.json");
    remove(&path).unwrap();

    save(&path, &note("first")).unwrap();
    fs::write(tmp_of(&path), b"x").unwrap();
    remove_tmp(&path).unwrap();
    assert!(path.exists() && !tmp_of(&path).exists());

    fs::write(tmp_of(&path), b"x").unwrap();
    remove(&path).unwrap();
    assert!(!path.exists() && !tmp_of(&path).exists());
    remove(&path).unwrap();
}
