use std::fs;

use plainview_core::fingerprint::sha256_file;
use plainview_core::Error;

#[test]
fn known_digest() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("abc.bin");
    fs::write(&p, b"abc").unwrap();
    assert_eq!(
        sha256_file(&p, &mut |_, _| {}).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn reports_progress_to_total() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("big.bin");
    let total: u64 = 3 * 1024 * 1024;
    fs::write(&p, vec![7u8; total as usize]).unwrap();

    let mut calls = Vec::new();
    sha256_file(&p, &mut |done, total| calls.push((done, total))).unwrap();

    assert_eq!(calls.last(), Some(&(total, total)));
    assert!(calls.windows(2).all(|w| w[0].0 <= w[1].0));
    assert!(calls.iter().all(|&(_, t)| t == total));
}

#[test]
fn missing_file_is_io_error_with_path() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("absent.bin");
    match sha256_file(&p, &mut |_, _| {}) {
        Err(Error::Io { path, .. }) => assert_eq!(path, p),
        other => panic!("expected Error::Io, got {other:?}"),
    }
}
