//! Tells the user about a newer version. Downloading and installing it is up to them.

use std::time::Duration;

use serde::Deserialize;

use crate::{error::Result, forge};

const LATEST: &str = "https://api.github.com/repos/mrabdullahsahin/budak/releases/latest";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

/// The latest version if it is newer than this one.
pub async fn newer() -> Result<Option<String>> {
    // No account and no identifier: GitHub only sees that some Budak asked.
    let request = forge::client().get(LATEST).timeout(Duration::from_secs(10));
    let release: Release = forge::send(request).await?.json().await?;
    let latest = release.tag_name.trim_start_matches('v').to_owned();
    Ok(is_newer(&latest, env!("CARGO_PKG_VERSION")).then_some(latest))
}

fn is_newer(latest: &str, current: &str) -> bool {
    let parts = |v: &str| -> Option<Vec<u32>> { v.split('.').map(|p| p.parse().ok()).collect() };
    match (parts(latest), parts(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn compares_numbers_not_text() {
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0.0", "0.2.1"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("0.3.0-beta", "0.2.0"));
    }
}
