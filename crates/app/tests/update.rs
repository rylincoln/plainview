use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use plainview_app::session::Session;
use plainview_app::store::Store;
use plainview_app::update::{api_url, check_at, newer, Update};
use tempfile::tempdir;

/// A web server on this computer that gives every request the same answer
/// and keeps the requests it was sent.
struct Server {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

fn serve(status: &str, body: &str) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/latest", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let (seen, status, body) = (requests.clone(), status.to_string(), body.to_string());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                request.push_str(&line);
            }
            seen.lock().unwrap().push(request);
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    Server { url, requests }
}

const PAGE: &str = "https://example.invalid/releases";

fn ask(server: &Server, current: &str) -> Result<Option<Update>, String> {
    check_at(&server.url, current, "tester/1.0", PAGE)
}

#[test]
fn versions_are_compared_number_by_number() {
    assert_eq!(newer("0.1.0", "v0.1.1").as_deref(), Some("0.1.1"));
    assert_eq!(newer("0.9.9", "1.0.0").as_deref(), Some("1.0.0"));
    assert_eq!(newer("0.9.0", "v0.10.0").as_deref(), Some("0.10.0"));
    assert_eq!(newer("1.2.3", "v1.2.3"), None);
    assert_eq!(newer("1.2.3", "v1.2.2"), None);
    // Not plain releases, so never offered.
    for tag in [
        "",
        "latest",
        "v1.3",
        "v1.3.0-rc1",
        "v1.3.0.1",
        "v1..0",
        "v-1.0.0",
        "1.3.x",
    ] {
        assert_eq!(newer("1.2.3", tag), None, "{tag}");
    }
    assert_eq!(newer("dev", "v9.9.9"), None);
}

#[test]
fn the_place_to_ask_is_worked_out_from_the_repository() {
    assert_eq!(
        api_url("https://github.com/someone/viewer").as_deref(),
        Some("https://api.github.com/repos/someone/viewer/releases?per_page=30")
    );
    assert!(api_url("https://github.com/someone/viewer/").is_some());
    for bad in [
        "",
        "https://example.com/someone/viewer",
        "https://github.com/someone",
        "https://github.com/someone/viewer/extra",
        "https://github.com/some one/viewer",
        "https://github.com/someone/viewer?x=1",
    ] {
        assert_eq!(api_url(bad), None, "{bad}");
    }
}

#[test]
fn a_newer_release_is_told_of_and_the_request_says_nothing_else() {
    let server = serve(
        "200 OK",
        r#"[{"tag_name": "v0.2.0", "html_url": "https://elsewhere.invalid/x"}]"#,
    );
    let update = ask(&server, "0.1.0").unwrap().unwrap();
    assert_eq!(update.version, "0.2.0");
    assert!(!update.test);
    // The page is the one the app was built with, not one the answer names.
    assert_eq!(update.url, PAGE);

    let requests = server.requests.lock().unwrap();
    let request = requests[0].to_ascii_lowercase();
    assert!(request.starts_with("get /latest http/1.1\r\n"));
    assert!(request.contains("user-agent: tester/1.0\r\n"));
    for header in ["cookie", "authorization", "referer", "x-"] {
        assert!(!request.contains(&format!("\r\n{header}")), "{header}");
    }
}

#[test]
fn test_versions_count_and_the_highest_version_is_the_one_offered() {
    // Newest first, as GitHub lists them, but that order is not relied on.
    let server = serve(
        "200 OK",
        r#"[
            {"tag_name": "v0.3.0", "draft": true},
            {"tag_name": "v0.2.1", "prerelease": false},
            {"tag_name": "v0.2.2", "prerelease": true},
            {"tag_name": "v0.2.0", "prerelease": true}
        ]"#,
    );
    let update = ask(&server, "0.1.0").unwrap().unwrap();
    assert_eq!((update.version.as_str(), update.test), ("0.2.2", true));
    let update = ask(&server, "0.2.1").unwrap().unwrap();
    assert_eq!(update.version, "0.2.2");
    assert_eq!(ask(&server, "0.2.2"), Ok(None));
}

#[test]
fn nothing_newer_and_odd_answers_offer_nothing() {
    for body in [
        r#"[{"tag_name": "v0.1.0"}]"#,
        r#"[{"tag_name": "v0.0.9"}, {"tag_name": "v0.1.0"}]"#,
        r#"[{"tag_name": "v0.2.0-beta"}]"#,
        r#"[{"tag_name": "v0.2.0", "draft": true}]"#,
        r#"[{"tag_name": 7}, {}, 3]"#,
        r#"[]"#,
    ] {
        assert_eq!(ask(&serve("200 OK", body), "0.1.0"), Ok(None), "{body}");
    }
    // No release has been made yet.
    assert_eq!(ask(&serve("404 Not Found", "{}"), "0.1.0"), Ok(None));
    assert!(ask(&serve("200 OK", "<html>"), "0.1.0").is_err());
    assert!(ask(&serve("200 OK", "{}"), "0.1.0").is_err());
    assert!(ask(&serve("403 Forbidden", "{}"), "0.1.0").is_err());
    assert!(check_at("http://127.0.0.1:1/latest", "0.1.0", "tester/1.0", PAGE).is_err());
}

#[test]
fn nothing_is_asked_until_the_user_has_said_yes() {
    let root = tempdir().unwrap();
    let session = Session::new(Store::new(root.path().join("app data")));
    let server = serve("200 OK", r#"[{"tag_name": "v9.0.0"}]"#);
    let ask = || session.check_update_at(&server.url, "0.1.0", "tester/1.0", PAGE);

    // Not yet answered.
    assert_eq!(session.settings().check_updates, None);
    assert_eq!(ask(), Ok(None));
    assert_eq!(
        session.set_check_updates(false).unwrap().check_updates,
        Some(false)
    );
    assert_eq!(ask(), Ok(None));
    assert!(server.requests.lock().unwrap().is_empty());

    session.set_check_updates(true).unwrap();
    assert_eq!(ask().unwrap().unwrap().version, "9.0.0");
    assert_eq!(server.requests.lock().unwrap().len(), 1);
    // The other settings are as they were.
    assert_eq!(session.settings().ffmpeg_dir, None);
}
