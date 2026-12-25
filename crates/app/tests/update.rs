use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use plainview_app::session::Session;
use plainview_app::store::Store;
use plainview_app::update::{api_url, check_at, newer, Computer, Update};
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

/// Asks as a Mac with Apple Silicon would.
fn ask(server: &Server, current: &str) -> Result<Option<Update>, String> {
    ask_as(server, current, Some(Computer::MacArm))
}

fn ask_as(
    server: &Server,
    current: &str,
    computer: Option<Computer>,
) -> Result<Option<Update>, String> {
    check_at(&server.url, current, "tester/1.0", PAGE, computer)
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
        r#"[{"tag_name": "v0.2.0", "html_url": "https://elsewhere.invalid/x",
            "assets": [{"name": "App_0.2.0_aarch64.dmg"}]}]"#,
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
            {"tag_name": "v0.3.0", "draft": true, "assets": [{"name": "App_0.3.0_aarch64.dmg"}]},
            {"tag_name": "v0.2.1", "prerelease": false, "assets": [{"name": "App_0.2.1_aarch64.dmg"}]},
            {"tag_name": "v0.2.2", "prerelease": true, "assets": [{"name": "App_0.2.2_aarch64.dmg"}]},
            {"tag_name": "v0.2.0", "prerelease": true, "assets": [{"name": "App_0.2.0_aarch64.dmg"}]}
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
        r#"[{"tag_name": "v0.1.0", "assets": [{"name": "A_aarch64.dmg"}]}]"#,
        r#"[{"tag_name": "v0.0.9", "assets": [{"name": "A_aarch64.dmg"}]},
            {"tag_name": "v0.1.0", "assets": [{"name": "A_aarch64.dmg"}]}]"#,
        r#"[{"tag_name": "v0.2.0-beta", "assets": [{"name": "A_aarch64.dmg"}]}]"#,
        r#"[{"tag_name": "v0.2.0", "draft": true, "assets": [{"name": "A_aarch64.dmg"}]}]"#,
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
    assert!(check_at(
        "http://127.0.0.1:1/latest",
        "0.1.0",
        "tester/1.0",
        PAGE,
        Some(Computer::MacArm)
    )
    .is_err());
}

#[test]
fn nothing_is_asked_until_the_user_has_said_yes() {
    let root = tempdir().unwrap();
    let session = Session::new(Store::new(root.path().join("app data")));
    let server = serve(
        "200 OK",
        r#"[{"tag_name": "v9.0.0", "assets": [{"name": "App_9.0.0_x64-setup.exe"}]}]"#,
    );
    let ask = || {
        session.check_update_at(
            &server.url,
            "0.1.0",
            "tester/1.0",
            PAGE,
            Some(Computer::Windows),
        )
    };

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

#[test]
fn each_computer_takes_only_its_own_files() {
    use Computer::*;
    for (computer, yes, no) in [
        (MacArm, "App_0.3.0_aarch64.dmg", "App_0.3.0_x64.dmg"),
        (MacIntel, "App_0.3.0_x64.dmg", "App_0.3.0_aarch64.dmg"),
        (Windows, "App_0.3.0_x64-setup.exe", "App_0.3.0_amd64.deb"),
        (Linux, "App_0.3.0_amd64.deb", "App_0.3.0_x64-setup.exe"),
    ] {
        assert!(computer.takes(yes), "{yes}");
        assert!(!computer.takes(no), "{no}");
        assert!(!computer.takes("SHA256SUMS.txt"));
    }
    assert!(Linux.takes("App-0.3.0-1.x86_64.rpm"));
    // A release made by hand may spell its files differently.
    assert!(Linux.takes("App_0.3.0_amd64.appimage"));
    assert!(Windows.takes("App_0.3.0_x64-Setup.EXE"));
}

#[test]
fn a_release_without_a_file_for_this_computer_is_not_offered() {
    let server = serve(
        "200 OK",
        r#"[
            {"tag_name": "v0.3.0", "assets": [
                {"name": "App_0.3.0_aarch64.dmg"}, {"name": "SHA256SUMS.txt"}]},
            {"tag_name": "v0.2.0", "prerelease": true, "assets": [
                {"name": "App_0.2.0_aarch64.dmg"}, {"name": "App_0.2.0_x64.dmg"},
                {"name": "App_0.2.0_x64-setup.exe"}, {"name": "App_0.2.0_amd64.deb"}]}
        ]"#,
    );
    let update = ask_as(&server, "0.2.0", Some(Computer::MacArm));
    assert_eq!(update.unwrap().unwrap().version, "0.3.0");
    for other in [Computer::MacIntel, Computer::Windows, Computer::Linux] {
        assert_eq!(ask_as(&server, "0.2.0", Some(other)), Ok(None), "{other:?}");
        // An older release that has this computer's file is still offered.
        let update = ask_as(&server, "0.1.0", Some(other)).unwrap().unwrap();
        assert_eq!((update.version.as_str(), update.test), ("0.2.0", true));
    }
    // A computer no installer is made for is offered nothing.
    assert_eq!(ask_as(&server, "0.1.0", None), Ok(None));
}

#[test]
fn a_release_with_no_files_or_odd_ones_is_never_offered() {
    for assets in [
        "",
        r#", "assets": []"#,
        r#", "assets": null"#,
        r#", "assets": "x""#,
        r#", "assets": [{}, {"name": 7}, {"name": "notes.txt"}]"#,
    ] {
        let body = format!(r#"[{{"tag_name": "v0.3.0"{assets}}}]"#);
        assert_eq!(ask(&serve("200 OK", &body), "0.2.0"), Ok(None), "{assets}");
    }
}

#[test]
fn this_computer_is_one_installers_are_made_for_or_none() {
    let made_for = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some(Computer::MacArm)
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some(Computer::MacIntel)
    } else if cfg!(target_os = "windows") {
        // The setup program also runs on Windows on ARM.
        Some(Computer::Windows)
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(Computer::Linux)
    } else {
        // Linux on ARM, for one: the Linux files are for x86-64 only.
        None
    };
    assert_eq!(Computer::this(), made_for);
}
