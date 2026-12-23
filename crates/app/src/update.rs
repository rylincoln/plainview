//! Asking whether a newer version of the app has been released. Besides the
//! speech model download this is the only use of the network, and it is made
//! only when the user has said it may be. The request says nothing about the
//! user, their computer or their cases; nothing is downloaded or installed.

use std::time::Duration;

use serde::Serialize;
use ureq::tls::{TlsConfig, TlsProvider};
use ureq::Agent;

/// How long to wait for an answer before giving up.
const PATIENCE: Duration = Duration::from_secs(10);

/// A released version newer than the one running.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Update {
    pub version: String,
    /// The page to get it from.
    pub url: String,
}

/// The three numbers of a version such as `1.2.3` or `v1.2.3`. One with
/// anything after them, such as `1.2.3-rc1`, is not a release to offer.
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

/// Where GitHub tells of the latest release of the repository at
/// `repository`, an address such as `https://github.com/owner/name`.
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
    (parts.next().is_none() && plain(owner) && plain(name))
        .then(|| format!("https://api.github.com/repos/{owner}/{name}/releases/latest"))
}

/// Asks `api` for the latest release and answers it if it is newer than
/// `current`. `agent` names this program to the server and `releases` is the
/// page a person is sent to. No release at all is not an error.
pub fn check_at(
    api: &str,
    current: &str,
    agent: &str,
    releases: &str,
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
    let tag = json.get("tag_name").and_then(|t| t.as_str()).unwrap_or("");
    Ok(newer(current, tag).map(|version| Update {
        version,
        // Never an address taken from the answer.
        url: releases.to_string(),
    }))
}

/// Asks GitHub whether the repository at `repository` has released a version
/// newer than `current`.
pub fn check(repository: &str, current: &str, agent: &str) -> Result<Option<Update>, String> {
    let api = api_url(repository).ok_or("This build does not know where its releases are.")?;
    let releases = format!("{}/releases/latest", repository.trim_end_matches('/'));
    check_at(&api, current, agent, &releases)
}
