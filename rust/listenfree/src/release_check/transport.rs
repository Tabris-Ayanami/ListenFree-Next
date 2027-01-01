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

async fn open_metadata(via_cli: bool) -> Result<Body, Failure> {
    #[cfg(not(windows))]
    let _ = via_cli;
    let path = format!("{API}/latest");
    let accept = "application/vnd.github+json";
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
    let response = http_client()?
        .get(format!("https://api.github.com/{path}"))
        .header("Accept", accept)
        .send().await.map_err(|_| Failure::Network)?;
    status(&response)?;
    Ok(Body::Http(response))
}

fn http_client() -> Result<Client, Failure> {
    // Preserve default Windows Internet Settings and environment proxy discovery.
    // TUN / system VPN routing remains OS-owned.
    Client::builder()
        .user_agent(concat!("ListenFree-Next/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(READ_TIMEOUT)
        .redirect_policy(Policy::none())
        .https_only(true)
        .no_gzip()
        .build()
        .map_err(|_| Failure::Network)
}

#[cfg(any(windows, test))]
fn installer_url(tag: &str) -> Result<Url, Failure> {
    let v = tag.strip_prefix('v').ok_or(Failure::Integrity)?;
    let version = semver::Version::parse(v).map_err(|_| Failure::Integrity)?;
    if !version.pre.is_empty() || !version.build.is_empty() || version.to_string() != v {
        return Err(Failure::Integrity);
    }
    Url::parse(&format!(
        "https://github.com/Tabris-Ayanami/ListenFree-Next/releases/download/{tag}/ListenFree-Next-{tag}-windows-x64-setup.exe"
    )).map_err(|_| Failure::Integrity)
}

#[cfg(any(windows, test))]
fn valid_content_range(value: &str, offset: u64, size: u64) -> bool {
    size > offset && value == format!("bytes {offset}-{}/{size}", size - 1)
}

#[cfg(any(windows, test))]
async fn open_installer(client: &Client, pkg: &super::Package, offset: u64, mut url: Url) -> Result<Response, Failure> {
    // Renew the signed CDN URL on retry, never persist/log it or trust notes.
    for _ in 0..4 {
        let mut request = client.get(url.clone()).header("Accept-Encoding", "identity");
        if offset > 0 {
            request = request.header("Range", format!("bytes={offset}-"));
        }
        let response = request.send().await.map_err(|_| Failure::Network)?;
        if matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            url = response.headers().get("location")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| Url::parse(s).ok())
                .filter(release_host).ok_or(Failure::Integrity)?;
            continue;
        }
        if response.status().as_u16() == 206 {
            let range = response.headers().get("content-range")
                .and_then(|v| v.to_str().ok()).ok_or(Failure::Integrity)?;
            if offset == 0 || !valid_content_range(range, offset, pkg.size) {
                return Err(Failure::Integrity);
            }
        } else {
            status(&response)?;
        }
        let expected = if response.status().as_u16() == 206 { pkg.size - offset } else { pkg.size };
        if response.content_length().is_some_and(|n| n != expected) ||
           response.headers().get("content-encoding").is_some_and(|v| v != "identity") {
            return Err(Failure::Integrity);
        }
        return Ok(response);
    }
    Err(Failure::Integrity)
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
        let body = open_metadata(via_cli).await?;
        transfer(body, &mut data, MAX_METADATA as u64, |_| {}).await?;
        Ok(data)
    })
    .await
    .map_err(|_| Failure::Network)?
}

// Resume a transiently interrupted stream in the same staging transaction.
// Discard the temporary file if all retries fail. Final full SHA-256 validation
// in install::verify is still mandatory before execution.
#[cfg(windows)]
pub(super) async fn download(
    pkg: &super::Package,
    file: tokio::fs::File,
    progress: &std::sync::atomic::AtomicU64,
) -> Result<(), Failure> {
    tokio::time::timeout(DOWNLOAD_TIMEOUT, download_from(
        &http_client()?, pkg, file, progress, installer_url(&pkg.tag)?
    )).await.map_err(|_| Failure::Network)?
}

#[cfg(any(windows, test))]
async fn download_from(
    client: &Client,
    pkg: &super::Package,
    file: tokio::fs::File,
    progress: &std::sync::atomic::AtomicU64,
    initial_url: Url,
) -> Result<(), Failure> {
    use std::{io::SeekFrom, sync::atomic::Ordering};
    use tokio::io::AsyncSeekExt;
    let mut out = tokio::io::BufWriter::with_capacity(128 * 1024, file);
    let mut offset = 0;
    for attempt in 0..6 {
        let result = async {
            let response = open_installer(client, pkg, offset, initial_url.clone()).await?;
            // A range-unaware server can answer 200. Never append a full
            // response to an existing prefix.
            if offset > 0 && response.status().as_u16() == 200 {
                out.seek(SeekFrom::Start(0)).await.map_err(|_| Failure::Storage)?;
                out.get_mut().set_len(0).await.map_err(|_| Failure::Storage)?;
                offset = 0;
                progress.store(0, Ordering::Relaxed);
            }
            let base = offset;
            let size = transfer(Body::Http(response), &mut out, pkg.size - base, |n| {
                offset = base + n;
                progress.store(offset, Ordering::Relaxed);
            }).await?;
            if base + size != pkg.size { return Err(Failure::Network); }
            Ok(())
        }.await;
        match result {
            Ok(()) => return out.into_inner().into_std().await.sync_all()
                .map_err(|_| Failure::Storage),
            Err(Failure::Network | Failure::RateLimited | Failure::Http(500..=599))
                if attempt < 5 && offset < pkg.size => {
                out.flush().await.map_err(|_| Failure::Storage)?;
                if out.get_ref().metadata().await.map_err(|_| Failure::Storage)?.len() != offset {
                    return Err(Failure::Storage);
                }
                tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
            }
            Err(error) => return Err(error),
        }
    }
    Err(Failure::Network)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installer_url_and_content_range_are_exact() {
        assert_eq!(installer_url("v1.3.0").unwrap().as_str(),
            "https://github.com/Tabris-Ayanami/ListenFree-Next/releases/download/v1.3.0/ListenFree-Next-v1.3.0-windows-x64-setup.exe");
        for bad in ["v1.3.0/evil", "v1.3.0?x=1", "v1.3.0+other", "v1.3.0-alpha", "1.3.0"] {
            assert!(installer_url(bad).is_err());
        }
        assert!(valid_content_range("bytes 3-9/10", 3, 10));
        for bad in ["bytes 0-9/10", "bytes 3-8/10", "bytes 3-9/11", "bytes 3-9/*"] {
            assert!(!valid_content_range(bad, 3, 10));
        }
        assert!(!valid_content_range("bytes 10-9/10", 10, 10));
    }
    #[tokio::test]
    async fn interrupted_response_resumes_exact_suffix() {
        use std::{io::{BufRead, BufReader, Write}, net::TcpListener, sync::atomic::AtomicU64};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for i in 0..2 {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&socket);
                let mut headers = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() { break; }
                    headers.push_str(&line.to_ascii_lowercase());
                }
                drop(reader);
                if i == 0 {
                    assert!(!headers.contains("range:"));
                    socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nabcde").unwrap();
                } else {
                    assert!(headers.contains("range: bytes=5-"));
                    socket.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 5-9/10\r\nContent-Length: 5\r\nConnection: close\r\n\r\nfghij").unwrap();
                }
                socket.flush().unwrap();
                // Give the client time to deliver the first partial chunk.
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let file_path = std::env::temp_dir().join(format!("lf-update-range-{:016x}", rand::random::<u64>()));
        let file = tokio::fs::File::create_new(&file_path).await.unwrap();
        let pkg = super::super::Package {
            tag: "v1.3.0".into(), id: 1, size: 10, sha256: String::new(),
        };
        // Loopback only: production uses the HTTPS-only system-aware client.
        let client = Client::builder().no_proxy().redirect_policy(Policy::none()).build().unwrap();
        let progress = AtomicU64::new(0);
        let result = tokio::time::timeout(Duration::from_secs(10),
            download_from(&client, &pkg, file, &progress, Url::parse(&format!("http://{addr}/test")).unwrap())).await;
        let data = std::fs::read(&file_path).unwrap();
        let _ = std::fs::remove_file(&file_path);
        result.unwrap().unwrap();
        server.join().unwrap();
        assert_eq!(data, b"abcdefghij");
        assert_eq!(progress.load(std::sync::atomic::Ordering::Relaxed), 10);
    }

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
