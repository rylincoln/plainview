use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use plainview_app::models::{fetch, list, Model, MODELS};
use plainview_core::fingerprint::sha256_file;
use tempfile::{tempdir, TempDir};

/// A web server on this computer that serves one file, whole or from a given
/// byte on, and notes the `Range` each request asked for.
struct Server {
    url: String,
    ranges: Arc<Mutex<Vec<Option<String>>>>,
}

impl Server {
    /// Serves `body`; with `honour_range` false it sends the whole file
    /// whatever was asked. `cut_at` ends each answer after that many bytes.
    fn start(body: Vec<u8>, honour_range: bool, cut_at: Option<usize>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.bin", listener.local_addr().unwrap());
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let seen = ranges.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut range = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        range = Some(value.trim().trim_end_matches('-').to_string());
                    }
                }
                seen.lock().unwrap().push(range.clone());
                let from = range
                    .filter(|_| honour_range)
                    .map(|r| r.parse::<usize>().unwrap());
                let rest = &body[from.unwrap_or(0).min(body.len())..];
                let head = match from {
                    Some(from) => format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\n",
                        body.len() - 1,
                        body.len()
                    ),
                    None => "HTTP/1.1 200 OK\r\n".to_string(),
                };
                let sent = &rest[..cut_at.unwrap_or(rest.len()).min(rest.len())];
                // The length promised is the whole of it, so a cut answer
                // looks to the client like a connection that broke.
                let _ = write!(
                    stream,
                    "{head}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    rest.len()
                );
                let _ = stream.write_all(sent);
            }
        });
        Server { url, ranges }
    }
}

struct Setup {
    root: TempDir,
    body: Vec<u8>,
    sha256: String,
}

impl Setup {
    fn new() -> Setup {
        let root = tempdir().unwrap();
        let body: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let whole = root.path().join("whole");
        fs::write(&whole, &body).unwrap();
        let sha256 = sha256_file(&whole, &mut |_, _| {}).unwrap();
        Setup { root, body, sha256 }
    }

    fn dst(&self) -> PathBuf {
        self.root.path().join("models").join("model.bin")
    }

    fn part(&self) -> PathBuf {
        self.root.path().join("models").join("model.bin.part")
    }

    fn fetch(&self, server: &Server) -> Result<Vec<u64>, String> {
        let mut seen = Vec::new();
        fetch(
            &server.url,
            &self.dst(),
            self.body.len() as u64,
            &self.sha256,
            &mut |n| seen.push(n),
            &AtomicBool::new(false),
        )?;
        Ok(seen)
    }
}

#[test]
fn a_model_is_fetched_checked_and_put_in_place() {
    let setup = Setup::new();
    let server = Server::start(setup.body.clone(), true, None);
    let seen = setup.fetch(&server).unwrap();
    assert_eq!(fs::read(setup.dst()).unwrap(), setup.body);
    assert!(!setup.part().exists());
    assert_eq!(seen.first(), Some(&0));
    assert_eq!(seen.last(), Some(&(setup.body.len() as u64)));
    assert!(seen.windows(2).all(|w| w[0] <= w[1]));
}

#[test]
fn a_broken_download_is_carried_on_from_where_it_stopped() {
    let setup = Setup::new();
    let breaking = Server::start(setup.body.clone(), true, Some(100_000));
    let error = setup.fetch(&breaking).unwrap_err();
    assert!(
        error.contains("ended early") || error.contains("broke off"),
        "{error}"
    );
    assert!(!setup.dst().exists());
    let had = fs::metadata(setup.part()).unwrap().len();
    assert!(had > 0 && had < setup.body.len() as u64);

    let server = Server::start(setup.body.clone(), true, None);
    let seen = setup.fetch(&server).unwrap();
    assert_eq!(server.ranges.lock().unwrap()[0], Some(had.to_string()));
    assert_eq!(seen.first(), Some(&had));
    assert_eq!(fs::read(setup.dst()).unwrap(), setup.body);
}

#[test]
fn a_server_that_sends_the_whole_file_again_is_coped_with() {
    let setup = Setup::new();
    fs::create_dir_all(setup.part().parent().unwrap()).unwrap();
    fs::write(setup.part(), &setup.body[..1000]).unwrap();
    let server = Server::start(setup.body.clone(), false, None);
    setup.fetch(&server).unwrap();
    assert_eq!(fs::read(setup.dst()).unwrap(), setup.body);
}

#[test]
fn a_file_with_the_wrong_checksum_is_deleted_and_never_put_in_place() {
    let setup = Setup::new();
    let mut other = setup.body.clone();
    other[5] ^= 1;
    let server = Server::start(other, true, None);
    let error = setup.fetch(&server).unwrap_err();
    assert!(error.contains("not the one expected"), "{error}");
    assert!(!setup.dst().exists());
    assert!(!setup.part().exists());
}

#[test]
fn a_missing_file_is_reported() {
    let setup = Setup::new();
    let error = fetch(
        "http://127.0.0.1:9/none",
        &setup.dst(),
        10,
        "00",
        &mut |_| {},
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert!(error.contains("Could not reach"), "{error}");
}

#[test]
fn stopping_keeps_what_was_fetched() {
    let setup = Setup::new();
    let server = Server::start(setup.body.clone(), true, None);
    let cancel = AtomicBool::new(false);
    let error = fetch(
        &server.url,
        &setup.dst(),
        setup.body.len() as u64,
        &setup.sha256,
        &mut |n| cancel.store(n > 0, Ordering::Relaxed),
        &cancel,
    )
    .unwrap_err();
    assert!(error.contains("stopped"), "{error}");
    assert!(setup.part().exists() && !setup.dst().exists());
}

#[test]
fn the_models_offered_are_listed_with_whether_they_are_here() {
    let root = tempdir().unwrap();
    let views = list(root.path());
    assert_eq!(views.len(), MODELS.len());
    assert!(views.iter().all(|v| !v.present));
    assert_eq!(views.iter().filter(|v| v.recommended).count(), 1);

    let fast = Model::find("fast").unwrap();
    fs::create_dir_all(fast.path(root.path()).parent().unwrap()).unwrap();
    fs::write(fast.path(root.path()), b"x").unwrap();
    assert!(list(root.path())
        .iter()
        .any(|v| v.id == "fast" && v.present));
    assert!(Model::find("other").is_none());
    for model in MODELS {
        assert!(model.url().starts_with("https://") && model.url().ends_with(model.file));
        assert_eq!(model.sha256.len(), 64);
    }
}

/// Fetches a model for real, into the folder named by `PLAINVIEW_MODEL_DIR`
/// (an app data folder): the small one, or the one named by
/// `PLAINVIEW_MODEL_ID`. Off by default: it uses the network and brings down
/// 190 MB or more. Run it with
/// `PLAINVIEW_MODEL_DIR=<dir> cargo test -p plainview-app --test models -- --ignored`.
#[test]
#[ignore]
fn a_model_can_really_be_fetched() {
    let dir = PathBuf::from(std::env::var("PLAINVIEW_MODEL_DIR").expect("PLAINVIEW_MODEL_DIR"));
    let id = std::env::var("PLAINVIEW_MODEL_ID").unwrap_or("fast".to_string());
    let model = Model::find(&id).unwrap();
    let mut last = 0;
    plainview_app::models::download(model, &dir, &mut |n| last = n, &AtomicBool::new(false))
        .unwrap();
    assert!(list(&dir).iter().any(|v| v.id == id && v.present));
    assert!(last == 0 || last == model.size_bytes);
}
