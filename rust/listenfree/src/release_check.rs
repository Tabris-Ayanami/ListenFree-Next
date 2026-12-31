//! Only GitHub's fixed repository, stable releases and the matching full
//! installer are eligible. A URL, command or checksum in release notes is never
//! trusted. Reuse an existing GitHub login locally. Public releases also work without any account.
use semver::Version;
use serde::Deserialize;

#[cfg(windows)]
mod install;
mod transport;
#[cfg(windows)]
pub(crate) use install::{clean_previous, stage};

const MAX_METADATA: usize = 1024 * 1024;
const MAX_INSTALLER: u64 = 256 * 1024 * 1024;

#[derive(Debug, PartialEq, Clone)]
pub(crate) struct Package {
    pub tag: String,
    id: u64,
    size: u64,
    sha256: String,
    cli_fallback: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Available(Package),
    UpToDate(String),
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) enum Failure {
    RateLimited,
    MissingPackage,
    Network,
    Http(u16),
    Integrity,
    Storage,
    UnsupportedInstall,
    Launch,
    Shutdown,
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
    id: u64,
    digest: Option<String>,
}

fn classify(data: &[u8], current: &str) -> Result<Outcome, Failure> {
    if data.len() > MAX_METADATA {
        return Err(Failure::Network);
    }
    let release: Release = serde_json::from_slice(data).map_err(|_| Failure::Network)?;
    let tag = release.tag_name;
    let version = tag
        .strip_prefix('v')
        .and_then(|v| Version::parse(v).ok())
        .ok_or(Failure::MissingPackage)?;
    if release.draft
        || release.prerelease
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || [version.major, version.minor, version.patch]
            .iter()
            .any(|&n| n > u16::MAX.into())
    {
        return Err(Failure::MissingPackage);
    }
    let name = format!("ListenFree-Next-{tag}-windows-x64-setup.exe");
    let mut matches = release
        .assets
        .into_iter()
        .filter(|asset| asset.name == name);
    let asset = matches.next().ok_or(Failure::MissingPackage)?;
    if matches.next().is_some()
        || asset.state != "uploaded"
        || asset.id == 0
        || !(1..=MAX_INSTALLER).contains(&asset.size)
    {
        return Err(Failure::MissingPackage);
    }
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(Failure::MissingPackage)?
        .to_ascii_lowercase();
    let installed = Version::parse(current).map_err(|_| Failure::UnsupportedInstall)?;
    if version <= installed {
        return Ok(Outcome::UpToDate(tag));
    }
    Ok(Outcome::Available(Package {
        tag,
        id: asset.id,
        size: asset.size,
        sha256,
        cli_fallback: false,
    }))
}

pub(crate) async fn check() -> Result<Outcome, Failure> {
    // Do not export or store account tokens. Only let an existing gh session
    // handle its own authenticated requests. A missing CLI never blocks updates.
    #[cfg(windows)]
    if let Ok(bytes) = transport::metadata(true).await {
        let mut result = classify(&bytes, env!("CARGO_PKG_VERSION"))?;
        if let Outcome::Available(pkg) = &mut result {
            pkg.cli_fallback = true;
        }
        return Ok(result);
    }
    let bytes = transport::metadata(false).await?;
    classify(&bytes, env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false,
            "assets": [{"name": format!("ListenFree-Next-{tag}-windows-x64-setup.exe"),
                "id": 36, "state":"uploaded", "size": 42, "digest": format!("sha256:{}", "e".repeat(64)),
                "url":"https://example.invalid/ignored.exe"}]
        })
    }

    fn parse(sample: &serde_json::Value, current: &str) -> Result<Outcome, Failure> {
        classify(sample.to_string().as_bytes(), current)
    }

    #[test]
    fn compare_numeric_versions_and_require_uploaded_installer() {
        let sample = release("v1.10.0");
        assert!(matches!(
            parse(&sample, "1.9.9"),
            Ok(Outcome::Available(Package { id: 36, .. }))
        ));
        for v in ["1.10.0", "2.0.0"] {
            assert!(matches!(parse(&sample, v), Ok(Outcome::UpToDate(_))));
        }
        for (key, val) in [
            ("name", serde_json::json!("unrelated.exe")),
            ("id", serde_json::json!(0)),
            ("size", serde_json::json!(0)),
            ("size", serde_json::json!(MAX_INSTALLER + 1)),
            ("state", serde_json::json!("starter")),
            ("digest", serde_json::json!(null)),
            ("digest", serde_json::json!("sha256:bad")),
        ] {
            let mut invalid = sample.clone();
            invalid["assets"][0][key] = val;
            assert_eq!(parse(&invalid, "1.0.0"), Err(Failure::MissingPackage));
        }
        let mut dup = sample.clone();
        dup["assets"]
            .as_array_mut()
            .unwrap()
            .push(sample["assets"][0].clone());
        assert_eq!(parse(&dup, "1.0.0"), Err(Failure::MissingPackage));
    }

    #[test]
    fn invalid_or_unpublished_releases_cannot_report_success() {
        for field in ["draft", "prerelease"] {
            let mut sample = release("v1.0.1");
            sample[field] = serde_json::json!(true);
            assert_eq!(parse(&sample, "1.0.0"), Err(Failure::MissingPackage));
        }
        for tag in [
            "v1.0.1-beta",
            "v1.0",
            "v1.0.0.1",
            "v1.0.1+dev",
            "test",
            "v65536.0.0",
        ] {
            assert_eq!(parse(&release(tag), "1.0.0"), Err(Failure::MissingPackage));
        }
        assert_eq!(classify(b"{}", "1.0.0"), Err(Failure::Network));
    }

    #[tokio::test]
    #[ignore = "requires this release to be published and readable"]
    async fn published_windows_release_matches_this_build() {
        assert_eq!(
            check().await,
            Ok(Outcome::UpToDate(format!("v{}", env!("CARGO_PKG_VERSION"))))
        );
    }
}
