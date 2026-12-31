use super::{Failure, MAX_METADATA, Source};
use std::time::Duration;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use zed_reqwest::{Client, Response, Url, redirect::Policy};

const API: &str = "repos/Tabris-Ayanami/ListenFree-Next/releases";
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

enum Body {
    Http(Response),
    #[cfg(windows)]
    Cli(tokio::process::Child),
}

fn release_host(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
}

fn status(response: &Response) -> Result<(), Failure> {
    match response.status().as_u16() {
        200 => Ok(()),
        403 if response
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|v| v == "0") =>
        {
            Err(Failure::Http(403))
        }
        401 | 403 | 404 => Err(Failure::AccessRequired),
        code => Err(Failure::Http(code)),
    }
}

async fn open(source: Source, token: Option<&str>, id: Option<u64>) -> Result<Body, Failure> {
    let (path, accept) = match id {
        Some(id) => (format!("{API}/assets/{id}"), "application/octet-stream"),
        None => (format!("{API}/latest"), "application/vnd.github+json"),
    };
    #[cfg(windows)]
    if source == Source::Cli {
        use std::{path::PathBuf, process::Stdio};
        let path_to_gh =
            PathBuf::from(std::env::var_os("ProgramFiles").ok_or(Failure::AccessRequired)?)
                .join(r"GitHub CLI\gh.exe");
        if !path_to_gh.is_absolute() || !path_to_gh.is_file() {
            return Err(Failure::AccessRequired);
        }
        // Let gh authenticate its own requests. Never invoke a shell, read
        // its token, use a PATH executable or open an interactive CLI prompt.
        let child = tokio::process::Command::new(path_to_gh)
            .args([
                "api",
                "--hostname",
                "github.com",
                "-H",
                &format!("Accept: {accept}"),
                &path,
            ])
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env_remove("GH_DEBUG")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| Failure::AccessRequired)?;
        return Ok(Body::Cli(child));
    }
    let client = Client::builder()
        .user_agent(concat!("ListenFree-Next/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(6))
        .redirect_policy(Policy::none())
        .https_only(true)
        .no_gzip()
        .build()
        .map_err(|_| Failure::Network)?;
    let mut req = client
        .get(format!("https://api.github.com/{path}"))
        .header("Accept", accept);
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let mut response = req.send().await.map_err(|_| Failure::Network)?;
    if id.is_some() && response.status().as_u16() == 302 {
        let url = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| Url::parse(s).ok())
            .filter(release_host)
            .ok_or(Failure::Integrity)?;
        // Fresh request without Authorization. Never persist or log a signed URL.
        response = client.get(url).send().await.map_err(|_| Failure::Network)?;
    }
    status(&response)?;
    Ok(Body::Http(response))
}

async fn transfer(
    mut body: Body,
    dest: &mut (impl AsyncWrite + Unpin),
    bound: u64,
    mut report: impl FnMut(u64),
) -> Result<u64, Failure> {
    let mut total = 0u64;
    #[cfg(windows)]
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let http;
        let part = match &mut body {
            Body::Http(response) => {
                let Some(bytes) = response.chunk().await.map_err(|_| Failure::Network)? else {
                    break;
                };
                http = bytes;
                http.as_ref()
            }
            #[cfg(windows)]
            Body::Cli(child) => {
                use tokio::io::AsyncReadExt;
                let count = child
                    .stdout
                    .as_mut()
                    .ok_or(Failure::Network)?
                    .read(&mut buffer)
                    .await
                    .map_err(|_| Failure::Network)?;
                if count == 0 {
                    if !child.wait().await.map_err(|_| Failure::Network)?.success() {
                        return Err(Failure::AccessRequired);
                    }
                    break;
                }
                &buffer[..count]
            }
        };
        total = total
            .checked_add(part.len() as u64)
            .filter(|n| *n <= bound)
            .ok_or(Failure::Integrity)?;
        dest.write_all(part).await.map_err(|_| Failure::Storage)?;
        report(total);
    }
    dest.flush().await.map_err(|_| Failure::Storage)?;
    Ok(total)
}

pub(super) async fn metadata(source: Source, token: Option<&str>) -> Result<Vec<u8>, Failure> {
    tokio::time::timeout(CHECK_TIMEOUT, async {
        let mut data = Vec::new();
        let body = open(source, token, None).await?;
        transfer(body, &mut data, MAX_METADATA as u64, |_| {}).await?;
        Ok(data)
    })
    .await
    .map_err(|_| Failure::Network)?
}

#[cfg(windows)]
pub(super) async fn download(
    pkg: &super::Package,
    file: tokio::fs::File,
    progress: &std::sync::atomic::AtomicU8,
) -> Result<(), Failure> {
    tokio::time::timeout(DOWNLOAD_TIMEOUT, async {
        let token = match pkg.source {
            Source::Credential => Some(super::credentials::read()?.ok_or(Failure::AccessRequired)?),
            _ => None,
        };
        let body = open(pkg.source, token.as_ref().map(|t| t.as_str()), Some(pkg.id)).await?;
        drop(token);
        let mut out = tokio::io::BufWriter::with_capacity(128 * 1024, file);
        let size = transfer(body, &mut out, pkg.size, |n| {
            progress.store(
                (n * 100 / pkg.size) as u8,
                std::sync::atomic::Ordering::Relaxed,
            );
        })
        .await?;
        if size != pkg.size {
            return Err(Failure::Integrity);
        }
        out.into_inner()
            .into_std()
            .await
            .sync_all()
            .map_err(|_| Failure::Storage)
    })
    .await
    .map_err(|_| Failure::Network)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_signed_download_to_https_github_asset_hosts() {
        let allowed = "https://release-assets.githubusercontent.com/a?sig=stub";
        assert!(release_host(&Url::parse(allowed).unwrap()));
        for url in [
            "http://release-assets.githubusercontent.com/a",
            "https://release-assets.githubusercontent.com.example.org/a",
            "https://user@objects.githubusercontent.com/a",
            "https://objects.githubusercontent.com:8443/a",
            "https://api.github.com/repos/unrelated",
        ] {
            assert!(!release_host(&Url::parse(url).unwrap()));
        }
    }
}
