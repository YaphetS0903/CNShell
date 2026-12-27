use super::network::Route;
use crate::updater_verify::verify_update_bytes;
use reqwest::{
    Client, StatusCode, Url,
    header::{ACCEPT, CONTENT_RANGE, RANGE},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tokio::{fs, io::AsyncWriteExt};
use tokio_util::sync::CancellationToken;

const REPO: &str = "YaphetS0903/CNShell";
const MAX_SIZE: u64 = 512 * 1024 * 1024;
const MAX_METADATA: usize = 2 * 1024 * 1024;
const ATTEMPTS: u8 = 4;
const NETWORK_ERROR: &str = "无法下载更新包，请检查更新代理或网络后重试。";
const DISK_ERROR: &str = "无法写入更新缓存，请检查可用空间和目录权限。";
pub(super) const STOPPED: &str = "已暂停下载，可稍后继续。";
static DOWNLOAD_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Progress {
    pub(super) received: u64,
    total: Option<u64>,
    attempt: u8,
    source: &'static str,
    phase: &'static str,
}

#[derive(Clone, Copy)]
pub(super) struct Package<'a> {
    pub url: &'a Url,
    pub version: &'a str,
    pub signature: &'a str,
    pub key: &'a str,
}

impl Package<'_> {
    fn github_asset(&self) -> Option<&str> {
        let file = self
            .url
            .path()
            .strip_prefix(&format!("/{REPO}/releases/download/v{}/", self.version))?;
        (self.url.host_str() == Some("github.com") && !file.is_empty() && !file.contains('/'))
            .then_some(file)
    }

    pub(super) fn path(&self, cache: &Path) -> PathBuf {
        let digest = Sha256::new()
            .chain_update(self.url.as_str())
            .chain_update(self.signature)
            .finalize();
        cache.join(format!("{digest:x}.part"))
    }
}

#[derive(Deserialize)]
struct Release {
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
}

async fn api_url(client: &Client, package: &Package<'_>) -> Option<Url> {
    let file = package.github_asset()?;
    let metadata = format!(
        "https://api.github.com/repos/{REPO}/releases/tags/v{}",
        package.version
    );
    let mut response = client
        .get(metadata)
        .header(ACCEPT, "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_METADATA {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    let release: Release = serde_json::from_slice(&body).ok()?;
    let asset = release.assets.iter().find(|asset| asset.name == file)?;
    Url::parse(&format!(
        "https://api.github.com/repos/{REPO}/releases/assets/{}",
        asset.id
    ))
    .ok()
}

fn content_range(value: &str, offset: u64, length: Option<u64>) -> Option<(u64, u64)> {
    let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = range.split_once('-')?;
    let first = first.parse::<u64>().ok()?;
    let last = last.parse::<u64>().ok()?;
    let total = total.parse::<u64>().ok()?;
    if first != offset
        || last < first
        || last >= total
        || total > MAX_SIZE
        || length.is_some_and(|n| n != last + 1 - first)
    {
        return None;
    }
    Some((last + 1, total))
}

enum Failure {
    Retry,
    Stop(&'static str),
}

impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Self::Stop(DISK_ERROR)
    }
}

impl From<reqwest::Error> for Failure {
    fn from(_: reqwest::Error) -> Self {
        Self::Retry
    }
}

fn validate_size(size: u64) -> Result<(), Failure> {
    if size > MAX_SIZE {
        Err(Failure::Stop("更新包超出允许大小，已停止下载。"))
    } else {
        Ok(())
    }
}

async fn once(
    client: &Client,
    url: &Url,
    path: &Path,
    progress: &mut Progress,
    send: &impl Fn(Progress),
) -> Result<(), Failure> {
    let offset = progress.received;
    let mut request = client
        .get(url.clone())
        .header(ACCEPT, "application/octet-stream");
    if offset > 0 {
        request = request.header(RANGE, format!("bytes={offset}-"));
    }
    let mut response = request.send().await?;
    let length = response.content_length();
    let (end, total) = match response.status() {
        StatusCode::PARTIAL_CONTENT => {
            let range = response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| content_range(s, offset, length))
                .ok_or(Failure::Retry)?;
            if progress.total.is_some_and(|t| t != range.1) {
                return Err(Failure::Retry);
            }
            (Some(range.0), Some(range.1))
        }
        StatusCode::OK => {
            // A server may ignore Range. Replace the old prefix, never append a full body.
            if let Some(n) = length {
                validate_size(n)?;
            }
            (length, length)
        }
        StatusCode::RANGE_NOT_SATISFIABLE if offset > 0 => {
            if response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|h| h.to_str().ok())
                .and_then(|h| h.strip_prefix("bytes */"))
                .and_then(|v| v.parse::<u64>().ok())
                == Some(offset)
            {
                return Ok(());
            }
            fs::remove_file(path).await?;
            progress.received = 0;
            progress.total = None;
            return Err(Failure::Retry);
        }
        _ => return Err(Failure::Retry),
    };
    let restart = response.status() == StatusCode::OK && offset > 0;
    let mut file = None;
    let mut last = Instant::now();
    while let Some(chunk) = response.chunk().await? {
        if chunk.is_empty() {
            continue;
        }
        let first = file.is_none();
        if first {
            if restart {
                fs::remove_file(path).await?;
                progress.received = 0;
            }
            progress.total = total;
            let mut options = fs::OpenOptions::new();
            options.write(true);
            if progress.received == 0 {
                options.create_new(true);
            } else {
                options.append(true);
            }
            file = Some(options.open(path).await?);
        }
        let next = progress.received + chunk.len() as u64;
        validate_size(next)?;
        if end.is_some_and(|end| next > end) {
            return Err(Failure::Retry);
        }
        let writer = file.as_mut().expect("file initialized on first chunk");
        writer.write_all(&chunk).await?;
        writer.flush().await?;
        progress.received = next;
        if first || last.elapsed() >= Duration::from_millis(200) {
            send(progress.clone());
            last = Instant::now();
        }
    }
    if file.is_none() || total.is_some_and(|n| progress.received != n) {
        return Err(Failure::Retry);
    }
    Ok(())
}

async fn prepare_cache(cache: &Path, path: &Path) -> Result<u64, String> {
    fs::create_dir_all(cache).await.map_err(|_| DISK_ERROR)?;
    let mut entries = fs::read_dir(cache).await.map_err(|_| DISK_ERROR)?;
    let mut offset = 0;
    while let Some(entry) = entries.next_entry().await.map_err(|_| DISK_ERROR)? {
        let item = entry.path();
        if item == path {
            let info = fs::symlink_metadata(path).await.map_err(|_| DISK_ERROR)?;
            if !info.is_file() || info.len() > MAX_SIZE {
                return Err(DISK_ERROR.into());
            }
            offset = info.len();
            if offset == 0 {
                fs::remove_file(path).await.map_err(|_| DISK_ERROR)?;
            }
        } else if item.extension().is_some_and(|ext| ext == "part")
            && item
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            let _ = fs::remove_file(item).await;
        }
    }
    Ok(offset)
}

pub(super) async fn download(
    package: Package<'_>,
    cache: &Path,
    route: &Route,
    cancel: &CancellationToken,
    send: impl Fn(Progress),
) -> Result<Vec<u8>, String> {
    let client = route
        .configure(Client::builder())
        .user_agent(concat!("CNshell/", env!("CARGO_PKG_VERSION")))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| NETWORK_ERROR)?;
    let _lock = DOWNLOAD_LOCK
        .try_lock()
        .map_err(|_| "已有更新包正在下载，请稍后重试。")?;
    let path = package.path(cache);
    let offset = prepare_cache(cache, &path).await?;
    let mut progress = Progress {
        received: offset,
        total: None,
        source: "GitHub Release",
        attempt: 1,
        phase: "connecting",
    };
    let mut api = None;
    for attempt in 1..=ATTEMPTS {
        progress.attempt = attempt;
        let alternate = attempt % 2 == 0 && package.github_asset().is_some();
        progress.source = if alternate {
            "GitHub API"
        } else {
            "GitHub Release"
        };
        progress.phase = if attempt == 1 {
            "connecting"
        } else {
            "retrying"
        };
        send(progress.clone());
        if attempt > 1 {
            tokio::select! {
                _ = cancel.cancelled() => return Err(STOPPED.into()),
                _ = tokio::time::sleep(Duration::from_secs(1 << (attempt - 2))) => {}
            }
        }
        if alternate && api.is_none() {
            api = tokio::select! {
                _ = cancel.cancelled() => return Err(STOPPED.into()),
                result = api_url(&client, &package) => result
            };
        }
        let url = if alternate && let Some(url) = &api {
            url
        } else {
            progress.source = "GitHub Release";
            package.url
        };
        progress.phase = "downloading";
        send(progress.clone());
        let result = tokio::select! {
            _ = cancel.cancelled() => return Err(STOPPED.into()),
            result = once(&client, url, &path, &mut progress, &send) => result
        };
        match result {
            Ok(()) => {
                progress.phase = "verifying";
                send(progress.clone());
                let bytes = fs::read(&path).await.map_err(|_| DISK_ERROR)?;
                if bytes.is_empty()
                    || bytes.len() as u64 != progress.received
                    || verify_update_bytes(&bytes, package.signature, package.key).is_err()
                {
                    let _ = fs::remove_file(&path).await;
                    return Err("更新包签名验证失败，已丢弃下载内容，请重新检查更新。".into());
                }
                if cancel.is_cancelled() {
                    return Err(STOPPED.into());
                }
                return Ok(bytes);
            }
            Err(Failure::Stop(message)) => return Err(message.into()),
            Err(Failure::Retry) => {}
        }
    }
    Err(if progress.received == 0 {
        NETWORK_ERROR.into()
    } else {
        "更新下载中断，已保留进度。请检查代理或网络后继续下载。".into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::network::Network;

    #[tokio::test]
    #[ignore = "explicit real GitHub download, never installs"]
    async fn github_release_through_system_proxy() {
        let route = Network::System.resolve().await.unwrap();
        println!("update route {}", route.label());
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.updater.json")).unwrap();
        let config = &config["plugins"]["updater"];
        let client = route
            .configure(Client::builder())
            .user_agent("CNshell-test")
            .read_timeout(Duration::from_secs(30))
            .build()
            .unwrap();
        let manifest: serde_json::Value = client
            .get(config["endpoints"][0].as_str().unwrap())
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        let platform = &manifest["platforms"]["darwin-aarch64"];
        let url = Url::parse(platform["url"].as_str().unwrap()).unwrap();
        let package = Package {
            url: &url,
            version: manifest["version"].as_str().unwrap(),
            signature: platform["signature"].as_str().unwrap(),
            key: config["pubkey"].as_str().unwrap(),
        };
        assert!(package.github_asset().is_some());
        println!("manifest {}", package.version);
        let dir = tempfile::tempdir().unwrap();
        let start = Instant::now();
        let api = api_url(&client, &package)
            .await
            .expect("official GitHub asset");
        let path = package.path(dir.path());
        let stop = CancellationToken::new();
        let first = download(package, dir.path(), &route, &stop, |progress| {
            if progress.received > 0 {
                stop.cancel();
            }
        })
        .await;
        assert_eq!(first.unwrap_err(), STOPPED);
        let offset = fs::metadata(&path).await.unwrap().len();
        assert!(offset > 0);
        println!("paused at {offset} bytes, resuming via GitHub API");
        let mut resumed = Progress {
            received: offset,
            total: None,
            attempt: 2,
            phase: "downloading",
            source: "GitHub API",
        };
        assert!(
            once(&client, &api, &path, &mut resumed, &|_| {})
                .await
                .is_ok()
        );
        let data = fs::read(&path).await.unwrap();
        assert!(resumed.received > offset);
        verify_update_bytes(&data, package.signature, package.key).unwrap();
        println!(
            "verified {} bytes {:x} in {:.2}s",
            data.len(),
            Sha256::digest(&data),
            start.elapsed().as_secs_f64()
        );
    }
}
#[cfg(test)]
mod http_tests {
    use super::*;
    use tokio::{io::AsyncReadExt, net::TcpListener};

    fn progress(received: u64) -> Progress {
        Progress {
            received,
            total: None,
            attempt: 1,
            source: "test",
            phase: "downloading",
        }
    }

    async fn server(response: &'static str) -> (Url, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = Url::parse(&format!("http://{}/asset", listener.local_addr().unwrap())).unwrap();
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
            }
            stream.write_all(response.as_bytes()).await.unwrap();
            String::from_utf8(request).unwrap().to_lowercase()
        });
        (url, task)
    }

    fn client() -> Client {
        Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap()
    }

    #[tokio::test]
    async fn resumes_across_sources_after_network_interruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update.part");
        let mut p = progress(0);
        let (first, request) = server("HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\nabcd").await;
        assert!(matches!(
            once(&client(), &first, &path, &mut p, &|_| {}).await,
            Err(Failure::Retry)
        ));
        assert!(!request.await.unwrap().contains("range:"));
        assert_eq!(p.received, 4);
        // Simulate another process launch, retaining only the downloaded prefix.
        let mut p = progress(prepare_cache(dir.path(), &path).await.unwrap());
        let (second,request)=server("HTTP/1.1 206 Partial Content\r\nContent-Length: 4\r\nContent-Range: bytes 4-7/8\r\n\r\nefgh").await;
        assert!(
            once(&client(), &second, &path, &mut p, &|_| {})
                .await
                .is_ok()
        );
        assert!(request.await.unwrap().contains("range: bytes=4-"));
        assert_eq!(fs::read(path).await.unwrap(), b"abcdefgh");
    }

    #[tokio::test]
    async fn rejects_wrong_range_and_replaces_prefix_if_server_ignores_range() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update.part");
        fs::write(&path, b"abc").await.unwrap();
        let mut p = progress(3);
        let (invalid,_)=server("HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 4-6/7\r\n\r\nefg").await;
        assert!(matches!(
            once(&client(), &invalid, &path, &mut p, &|_| {}).await,
            Err(Failure::Retry)
        ));
        assert_eq!(fs::read(&path).await.unwrap(), b"abc");
        let (full, _) = server("HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabcdef").await;
        assert!(once(&client(), &full, &path, &mut p, &|_| {}).await.is_ok());
        assert_eq!(fs::read(path).await.unwrap(), b"abcdef");
        assert_eq!(p.received, 6);
    }

    #[tokio::test]
    async fn handles_completed_and_invalid_partial_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update.part");
        fs::write(&path, b"abc").await.unwrap();
        let mut p = progress(3);
        let (complete, _) =
            server("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */3\r\n\r\n").await;
        assert!(
            once(&client(), &complete, &path, &mut p, &|_| {})
                .await
                .is_ok()
        );
        assert_eq!(fs::read(&path).await.unwrap(), b"abc");
        let (short, _) =
            server("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */2\r\n\r\n").await;
        assert!(matches!(
            once(&client(), &short, &path, &mut p, &|_| {}).await,
            Err(Failure::Retry)
        ));
        assert!(!path.exists());
        assert_eq!(p.received, 0);
    }

    #[test]
    fn enforces_range_length_and_cache_identity() {
        assert_eq!(content_range("bytes 0-3/4", 0, Some(4)), Some((4, 4)));
        assert_eq!(content_range("bytes 1-3/4", 1, Some(4)), None);
        assert_eq!(content_range("bytes 0-3/3", 0, None), None);
        assert_eq!(content_range("bytes 0-3/99999999999", 0, None), None);
        let url =
            Url::parse("https://github.com/YaphetS0903/CNShell/releases/download/v0.3.0/file.exe")
                .unwrap();
        let mut p = Package {
            url: &url,
            version: "0.3.0",
            signature: "first",
            key: "key",
        };
        assert_eq!(p.github_asset(), Some("file.exe"));
        let path = p.path(Path::new("cache"));
        p.signature = "changed";
        assert_ne!(p.path(Path::new("cache")), path);
        p.version = "0.3.1";
        assert!(p.github_asset().is_none());
    }
}
