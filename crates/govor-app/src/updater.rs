//! Optional, disableable update checker (sends no telemetry or user data).

use std::time::Duration;

use anyhow::{Context, Result, bail};
use semver::Version;
use serde::Deserialize;

/// Latest published release of this project (GitHub skips drafts and pre-releases here).
const RELEASES_URL: &str = "https://api.github.com/repos/karilca/TinyASR-Flow/releases/latest";
/// Release pages are only opened in the browser when they are on this site.
const RELEASE_PAGE_PREFIX: &str = "https://github.com/";

#[derive(Debug, Deserialize)]
struct ReleaseInfo {
    tag_name: String,
    html_url: String,
}

/// A release newer than the running app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRelease {
    pub version: String,
    pub url: String,
}

/// Address of the release feed; `GOVOR_UPDATE_URL` overrides it for tests and forks.
pub fn endpoint() -> String {
    std::env::var("GOVOR_UPDATE_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| RELEASES_URL.to_string())
}

/// Returns the release at `endpoint` when it is newer than the running app, `None` when the app
/// is up to date, and an error when the answer could not be fetched or understood.
pub fn check_for_update_blocking(endpoint: &str) -> Result<Option<NewRelease>> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let info: ReleaseInfo = rt.block_on(async {
        let client = reqwest::Client::builder()
            .user_agent(concat!("govor/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(10))
            .build()?;
        let resp = client.get(endpoint).send().await?.error_for_status()?;
        anyhow::Ok(resp.json().await?)
    })?;
    newer_release(env!("CARGO_PKG_VERSION"), info)
}

fn newer_release(current: &str, info: ReleaseInfo) -> Result<Option<NewRelease>> {
    let current = Version::parse(current)?;
    let tag = info.tag_name.trim();
    let latest = Version::parse(tag.trim_start_matches('v'))
        .with_context(|| format!("release tag {tag:?} is not a version"))?;
    if latest <= current {
        return Ok(None);
    }
    if !info.html_url.starts_with(RELEASE_PAGE_PREFIX) {
        bail!("unexpected release page address");
    }
    Ok(Some(NewRelease {
        version: latest.to_string(),
        url: info.html_url,
    }))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    fn info(tag: &str, url: &str) -> ReleaseInfo {
        ReleaseInfo {
            tag_name: tag.to_string(),
            html_url: url.to_string(),
        }
    }

    /// Serves one HTTP answer on localhost and returns its address.
    fn serve(status: &str, body: &str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let answer = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            stream.write_all(answer.as_bytes()).unwrap();
        });
        url
    }

    #[test]
    fn only_a_higher_version_counts_as_new() {
        let page = "https://github.com/karilca/TinyASR-Flow/releases/tag/v0.10.0";
        let new = newer_release("0.9.0", info("v0.10.0", page)).unwrap();
        assert_eq!(
            new,
            Some(NewRelease {
                version: "0.10.0".to_string(),
                url: page.to_string()
            })
        );
        assert_eq!(
            newer_release("0.10.0", info("v0.10.0", page)).unwrap(),
            None
        );
        assert_eq!(
            newer_release("0.11.0", info("v0.10.0", page)).unwrap(),
            None
        );
    }

    #[test]
    fn rejects_bad_tags_and_foreign_pages() {
        assert!(newer_release("0.1.0", info("latest", "https://github.com/x")).is_err());
        assert!(newer_release("0.1.0", info("v9.0.0", "https://example.com/x")).is_err());
    }

    #[test]
    fn reads_the_feed_and_reports_failures_as_errors() {
        let body = r#"{"tag_name":"v99.0.0","html_url":"https://github.com/a/b/releases/tag/v99.0.0","assets":[]}"#;
        let found = check_for_update_blocking(&serve("200 OK", body)).unwrap();
        assert_eq!(found.map(|r| r.version).as_deref(), Some("99.0.0"));
        assert!(check_for_update_blocking(&serve("404 Not Found", "{}")).is_err());
    }
}
