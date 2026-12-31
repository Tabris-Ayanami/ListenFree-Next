//! A manual check for the complete Windows installer published by this project.
//! Never take a download URL or an executable command from release metadata.
use semver::Version;
use serde::Deserialize;
use std::time::Duration;

const ENDPOINT: &str =
    "https://api.github.com/repos/Tabris-Ayanami/ListenFree-Next/releases/latest";
const MAX_METADATA: usize = 1024 * 1024;

#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Available { tag: String },
    UpToDate { tag: String },
    AccessRequired,
    MissingPackage,
    HttpError(u16),
    NetworkError,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
}

fn classify(data: &[u8], current: &str) -> Outcome {
    if data.len() > MAX_METADATA {
        return Outcome::NetworkError;
    }
    let Ok(release) = serde_json::from_slice::<Release>(data) else {
        return Outcome::NetworkError;
    };
    let tag = release.tag_name;
    let Some(version) = tag.strip_prefix('v').and_then(|s| Version::parse(s).ok()) else {
        return Outcome::MissingPackage;
    };
    if release.draft || release.prerelease || !version.pre.is_empty() || !version.build.is_empty() {
        return Outcome::MissingPackage;
    }
    let installer = format!("ListenFree-Next-{tag}-windows-x64-setup.exe");
    if !release
        .assets
        .iter()
        .any(|a| a.name == installer && a.state == "uploaded" && a.size > 0)
    {
        return Outcome::MissingPackage;
    }
    let Ok(installed) = Version::parse(current) else {
        return Outcome::NetworkError;
    };
    if version > installed {
        Outcome::Available { tag }
    } else {
        Outcome::UpToDate { tag }
    }
}

// The repository is private. Delegate authentication to the user's existing
// GitHub CLI session, with no token export, shell, PATH lookup or sign-in UI.
#[cfg(windows)]
async fn authenticated_metadata() -> Option<Vec<u8>> {
    let path =
        std::path::PathBuf::from(std::env::var_os("ProgramFiles")?).join(r"GitHub CLI\gh.exe");
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    let mut cmd = tokio::process::Command::new(path);
    cmd.args([
        "api",
        "--hostname",
        "github.com",
        "repos/Tabris-Ayanami/ListenFree-Next/releases/latest",
    ])
    .env("GH_PROMPT_DISABLED", "1")
    .env("GH_NO_UPDATE_NOTIFIER", "1")
    .env_remove("GH_DEBUG")
    .stdin(std::process::Stdio::null())
    .stderr(std::process::Stdio::null())
    .creation_flags(0x0800_0000)
    .kill_on_drop(true);
    let response = tokio::time::timeout(Duration::from_secs(10), cmd.output())
        .await
        .ok()?
        .ok()?;
    response.status.success().then_some(response.stdout)
}

pub(crate) async fn check() -> Outcome {
    let current = env!("CARGO_PKG_VERSION");
    #[cfg(windows)]
    if let Some(bytes) = authenticated_metadata().await {
        return classify(&bytes, current);
    }
    let Ok(client) = zed_reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("ListenFree-Next/", env!("CARGO_PKG_VERSION")))
        .build()
    else {
        return Outcome::NetworkError;
    };
    let Ok(mut response) = client
        .get(ENDPOINT)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    else {
        return Outcome::NetworkError;
    };
    match response.status().as_u16() {
        200 => {}
        401 | 404 => return Outcome::AccessRequired,
        code => return Outcome::HttpError(code),
    }
    let mut bytes = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) if bytes.len().saturating_add(chunk.len()) <= MAX_METADATA => {
                bytes.extend_from_slice(&chunk)
            }
            Ok(None) => return classify(&bytes, current),
            _ => return Outcome::NetworkError,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false,
            "assets": [{"name": format!("ListenFree-Next-{tag}-windows-x64-setup.exe"), "state":"uploaded", "size": 42}]
        })
    }

    #[test]
    fn compare_numeric_versions_and_require_uploaded_installer() {
        let mut sample = release("v1.10.0");
        assert!(matches!(
            classify(sample.to_string().as_bytes(), "1.9.9"),
            Outcome::Available { .. }
        ));
        for v in ["1.10.0", "2.0.0"] {
            assert!(matches!(
                classify(sample.to_string().as_bytes(), v),
                Outcome::UpToDate { .. }
            ));
        }
        for (key, val) in [
            ("name", serde_json::json!("unrelated.exe")),
            ("size", serde_json::json!(0)),
            ("state", serde_json::json!("starter")),
        ] {
            sample = release("v1.10.0");
            sample["assets"][0][key] = val;
            assert_eq!(
                classify(sample.to_string().as_bytes(), "1.0.0"),
                Outcome::MissingPackage
            );
        }
    }

    #[test]
    fn invalid_or_unpublished_releases_cannot_report_success() {
        for field in ["draft", "prerelease"] {
            let mut sample = release("v1.0.1");
            sample[field] = serde_json::json!(true);
            assert_eq!(
                classify(sample.to_string().as_bytes(), "1.0.0"),
                Outcome::MissingPackage
            );
        }
        for tag in ["v1.0.1-beta", "v1.0", "v1.0.0.1", "v1.0.1+dev", "test"] {
            assert_eq!(
                classify(release(tag).to_string().as_bytes(), "1.0.0"),
                Outcome::MissingPackage
            );
        }
        assert_eq!(classify(b"{}", "1.0.0"), Outcome::NetworkError);
    }

    #[tokio::test]
    #[ignore = "requires this release to be published and readable"]
    async fn published_windows_release_matches_this_build() {
        assert_eq!(
            check().await,
            Outcome::UpToDate {
                tag: format!("v{}", env!("CARGO_PKG_VERSION")),
            }
        );
    }
}
