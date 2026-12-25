//! Asking whether a newer version of the app has been released. Besides the
//! speech model download this is the only use of the network, and it is made
//! only when the user has said it may be. The request says nothing about the
//! user, their computer or their cases; nothing is downloaded or installed.
//! Which releases have a file for this kind of computer is read from the
//! answer, not asked for.

use std::time::Duration;

use serde::Serialize;
use ureq::tls::{TlsConfig, TlsProvider};
use ureq::Agent;

/// How long to wait for an answer before giving up.
const PATIENCE: Duration = Duration::from_secs(10);

/// How many of the newest releases are asked about.
const LOOKED_AT: usize = 30;

/// A released version newer than the one running.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Update {
    pub version: String,
    /// The page to get it from.
    pub url: String,
    /// Whether it was published as a test version (a "pre-release").
    pub test: bool,
}

/// A kind of computer that installers are made for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Computer {
    /// A Mac with Apple Silicon.
    MacArm,
    /// A Mac with an Intel processor.
    MacIntel,
    Windows,
    Linux,
}

impl Computer {
    /// The kind this program was built for, if installers are made for it.
    pub fn this() -> Option<Computer> {
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Computer::MacArm)
        } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            Some(Computer::MacIntel)
        } else if cfg!(target_os = "windows") {
            // The setup program also runs on Windows on ARM.
            Some(Computer::Windows)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            // The Linux files are for x86-64 only.
            Some(Computer::Linux)
        } else {
            None
        }
    }

    /// Whether a release's file called `file` is an installer for this kind
    /// of computer, going by how the name ends.
    pub fn takes(self, file: &str) -> bool {
        let endings: &[&str] = match self {
            Computer::MacArm => &["_aarch64.dmg"],
            Computer::MacIntel => &["_x64.dmg"],
            Computer::Windows => &["-setup.exe"],
            Computer::Linux => &[".deb", ".rpm", ".appimage"],
        };
        let file = file.to_lowercase();
        endings.iter().any(|ending| file.ends_with(ending))
    }
}

/// The three numbers of a version such as `1.2.3` or `v1.2.3`. One with
/// anything after them, such as `1.2.3-rc1`, is not a version to offer.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.');
    let mut out = [0; 3];
    for number in &mut out {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

/// The version that the release tag `tag` names, if it is newer than
/// `current`.
pub fn newer(current: &str, tag: &str) -> Option<String> {
    let (running, released) = (numbers(current)?, numbers(tag)?);
    (released > running).then(|| released.map(|n| n.to_string()).join("."))
}

/// Where GitHub lists the newest releases of the repository at `repository`,
/// an address such as `https://github.com/owner/name`. Test versions are in
/// that list; its "latest release" leaves them out.
pub fn api_url(repository: &str) -> Option<String> {
    let path = repository
        .trim_end_matches('/')
        .strip_prefix("https://github.com/")?;
    let mut parts = path.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let plain = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    (parts.next().is_none() && plain(owner) && plain(name)).then(|| {
        format!("https://api.github.com/repos/{owner}/{name}/releases?per_page={LOOKED_AT}")
    })
}

/// Asks `api` for the newest releases and answers the highest version among
/// them if it is newer than `current`, whether it was published as a full
/// release or as a test version; drafts do not count, and neither does a
/// release with no file for `computer`, so nobody is sent to a page that has
/// nothing for them. `agent` names this
/// program to the server and `releases` is the page a person is sent to. No
/// release at all is not an error.
pub fn check_at(
    api: &str,
    current: &str,
    agent: &str,
    releases: &str,
    computer: Option<Computer>,
) -> Result<Option<Update>, String> {
    let config = Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .build(),
        )
        .timeout_global(Some(PATIENCE))
        .http_status_as_error(false)
        .build();
    let http: Agent = config.into();
    let mut response = http
        .get(api)
        .header("User-Agent", agent)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Could not ask about new versions: {e}"))?;
    match response.status().as_u16() {
        200 => {}
        // Nothing has been released yet.
        404 => return Ok(None),
        status => {
            return Err(format!(
                "Asking about new versions answered with status {status}."
            ))
        }
    }
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("The answer about new versions broke off: {e}"))?;
    let json: serde_json::Value = serde_json::from_str(&body)
        .map_err(|_| "The answer about new versions could not be understood.".to_string())?;
    let list = json
        .as_array()
        .ok_or("The answer about new versions could not be understood.")?;
    let flag = |release: &serde_json::Value, name: &str| {
        release.get(name).and_then(|v| v.as_bool()).unwrap_or(false)
    };
    let newest = list
        .iter()
        .filter(|release| !flag(release, "draft"))
        .filter(|release| {
            let files = release.get("assets").and_then(|v| v.as_array());
            let mut names = files
                .into_iter()
                .flatten()
                .filter_map(|file| file.get("name")?.as_str());
            names.any(|name| computer.is_some_and(|computer| computer.takes(name)))
        })
        .filter_map(|release| {
            let tag = release.get("tag_name")?.as_str()?;
            Some((numbers(tag)?, tag, flag(release, "prerelease")))
        })
        .max_by_key(|(numbers, _, _)| *numbers);
    Ok(newest.and_then(|(_, tag, test)| {
        newer(current, tag).map(|version| Update {
            version,
            // Never an address taken from the answer.
            url: releases.to_string(),
            test,
        })
    }))
}

/// Asks GitHub whether the repository at `repository` has released a version
/// newer than `current`.
pub fn check(repository: &str, current: &str, agent: &str) -> Result<Option<Update>, String> {
    let api = api_url(repository).ok_or("This build does not know where its releases are.")?;
    let releases = format!("{}/releases", repository.trim_end_matches('/'));
    check_at(&api, current, agent, &releases, Computer::this())
}
