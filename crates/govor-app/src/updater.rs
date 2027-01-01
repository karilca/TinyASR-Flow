//! Optional, disableable update checker (sends no telemetry or user data).

use std::time::Duration;

use semver::Version;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct ReleaseInfo {
    tag_name: String,
    html_url: String,
}

/// Checks whether a newer release tag exists at `endpoint` (GitHub Releases JSON format).
/// Silently returns `None` when offline or disabled.
pub fn check_for_update_blocking(endpoint: &str) -> Option<(String, String)> {
    let current = Version::parse(env!("CARGO_PKG_VERSION")).ok()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    rt.block_on(async {
        let client = reqwest::Client::builder()
            .user_agent(concat!("govor/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(5))
            .build()
            .ok()?;
        let resp = client.get(endpoint).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let info: ReleaseInfo = resp.json().await.ok()?;
        let ver_str = info.tag_name.trim().trim_start_matches('v');
        let latest = Version::parse(ver_str).ok()?;
        (latest > current).then_some((latest.to_string(), info.html_url))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        let cur = Version::parse("0.1.0").unwrap();
        let next = Version::parse("0.2.0").unwrap();
        assert!(next > cur);
    }
}
