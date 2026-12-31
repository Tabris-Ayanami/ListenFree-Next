use super::{Failure, MAX_METADATA};
use std::time::Duration;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use zed_reqwest::{Client, Response, Url, redirect::Policy};

const API: &str = "repos/Tabris-Ayanami/ListenFree-Next/releases";
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);

enum Body {
    Http(Response),
    #[cfg(windows)]
    Cli {
        child: tokio::process::Child,
        buffer: Vec<u8>,
    },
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
        429 => Err(Failure::RateLimited),
        403 if response
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|v| v == "0") =>
        {
            Err(Failure::RateLimited)
        }
        404 => Err(Failure::MissingPackage),
        code => Err(Failure::Http(code)),
    }
}

async fn open(via_cli: bool, id: Option<u64>) -> Result<Body, Failure> {
    #[cfg(not(windows))]
    let _ = via_cli;
    let (path, accept) = match id {
        Some(id) => (format!("{API}/assets/{id}"), "application/octet-stream"),
        None => (format!("{API}/latest"), "application/vnd.github+json"),
    };
    #[cfg(windows)]
    if via_cli {
        use std::{path::PathBuf, process::Stdio};
        let path_to_gh = PathBuf::from(std::env::var_os("ProgramFiles").ok_or(Failure::Network)?)
            .join(r"GitHub CLI\gh.exe");
        if !path_to_gh.is_absolute() || !path_to_gh.is_file() {
            return Err(Failure::Network);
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
            .map_err(|_| Failure::Network)?;
        return Ok(Body::Cli {
            child,
            buffer: vec![0; 64 * 1024],
        });
    }
    let client = Client::builder()
        .user_agent(concat!("ListenFree-Next/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(6))
        .read_timeout(READ_TIMEOUT)
        .redirect_policy(Policy::none())
        .https_only(true)
        .no_gzip()
        .build()
        .map_err(|_| Failure::Network)?;
    let req = client
        .get(format!("https://api.github.com/{path}"))
        .header("Accept", accept);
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

#[cfg(windows)]
async fn cli_io<T>(io: impl Future<Output = std::io::Result<T>>) -> Result<T, Failure> {
    tokio::time::timeout(READ_TIMEOUT, io)
        .await
        .map_err(|_| Failure::Network)?
        .map_err(|_| Failure::Network)
}

async fn transfer(
    mut body: Body,
    dest: &mut (impl AsyncWrite + Unpin),
    bound: u64,
    mut report: impl FnMut(u64),
) -> Result<u64, Failure> {
    let mut total = 0u64;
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
            Body::Cli { child, buffer } => {
                use tokio::io::AsyncReadExt;
                let stdout = child.stdout.as_mut().ok_or(Failure::Network)?;
                let count = cli_io(stdout.read(buffer)).await?;
                if count == 0 {
                    if !cli_io(child.wait()).await?.success() {
                        return Err(Failure::Network);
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

pub(super) async fn metadata(via_cli: bool) -> Result<Vec<u8>, Failure> {
    tokio::time::timeout(CHECK_TIMEOUT, async {
        let mut data = Vec::new();
        let body = open(via_cli, None).await?;
        transfer(body, &mut data, MAX_METADATA as u64, |_| {}).await?;
        Ok(data)
    })
    .await
    .map_err(|_| Failure::Network)?
}

// A desktop-launched gh may lack HTTPS_PROXY even when Windows has a proxy.
// Use the system-aware client for the public asset regardless of how the
// metadata was fetched. Only retry before writing any bytes, for the same ID.
#[cfg(windows)]
async fn open_installer(pkg: &super::Package) -> Result<Body, Failure> {
    let id = Some(pkg.id);
    let result = tokio::time::timeout(CHECK_TIMEOUT, open(false, id))
        .await
        .unwrap_or(Err(Failure::Network));
    match result {
        Err(
            Failure::Network | Failure::RateLimited | Failure::MissingPackage | Failure::Http(_),
        ) if pkg.cli_fallback => open(true, id).await,
        other => other,
    }
}

#[cfg(windows)]
pub(super) async fn download(
    pkg: &super::Package,
    file: tokio::fs::File,
    progress: &std::sync::atomic::AtomicU8,
) -> Result<(), Failure> {
    tokio::time::timeout(DOWNLOAD_TIMEOUT, async {
        let body = open_installer(pkg).await?;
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
