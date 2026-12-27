// Only the native updater selects the download URL, signature and public key.
// The webview gets an opaque resource, never a command for installing arbitrary bytes.
mod download;
mod network;

use download::{Package, Progress, download};
use network::{Network, Route};
use serde::Serialize;
use std::{sync::Arc, time::Duration};
use tauri::{Manager, Resource, ResourceId, Webview, ipc::Channel};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio_util::sync::CancellationToken;

struct Candidate {
    update: Update,
    key: String,
    route: Route,
    cancel: CancellationToken,
    verified: tokio::sync::Mutex<Option<Vec<u8>>>,
}

impl Resource for Candidate {
    fn close(self: Arc<Self>) {
        self.cancel.cancel();
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Metadata {
    rid: ResourceId,
    version: String,
    current_version: String,
    body: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct CheckResult {
    route: &'static str,
    update: Option<Metadata>,
}

fn main_window(webview: &Webview) -> Result<(), String> {
    if webview.label() != "main" {
        return Err("请在主窗口更新。".into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn update_check(
    webview: Webview,
    network: Network,
) -> Result<CheckResult, String> {
    main_window(&webview)?;
    let key = webview
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|v| v.get("pubkey"))
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .ok_or("endpoints are not configured")?
        .to_owned();
    let route = network.resolve().await?;
    let label = route.label();
    let configure = route.clone();
    let updater = webview
        .updater_builder()
        .timeout(Duration::from_secs(20))
        .configure_client(move |client| configure.configure(client))
        .build()
        .map_err(|_| "更新通道配置无效。")?;
    let result = updater
        .check()
        .await
        .map_err(|_| format!("无法连接自动更新服务（{label}），请检查网络或更新代理后重试。"))?;
    let update = if let Some(update) = result {
        let url = &update.download_url;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || update.signature.is_empty()
        {
            return Err("更新包地址或签名无效。".into());
        }
        let version = update.version.clone();
        let current_version = update.current_version.clone();
        let body = update.body.clone();
        let rid = webview.resources_table().add(Candidate {
            update,
            key,
            route,
            cancel: CancellationToken::new(),
            verified: Default::default(),
        });
        Some(Metadata {
            rid,
            version,
            current_version,
            body,
        })
    } else {
        None
    };
    Ok(CheckResult {
        route: label,
        update,
    })
}

fn candidate(webview: &Webview, rid: ResourceId) -> Result<Arc<Candidate>, String> {
    main_window(webview)?;
    webview
        .resources_table()
        .get::<Candidate>(rid)
        .map_err(|_| "请重新检查更新。".into())
}

#[tauri::command]
pub(crate) async fn update_download(
    webview: Webview,
    rid: ResourceId,
    on_progress: Channel<Progress>,
) -> Result<(), String> {
    let checked = candidate(&webview, rid)?;
    let mut verified = checked
        .verified
        .try_lock()
        .map_err(|_| "正在下载，请稍候。")?;
    if verified.is_some() {
        return Ok(());
    }
    let package = Package {
        url: &checked.update.download_url,
        version: &checked.update.version,
        signature: &checked.update.signature,
        key: &checked.key,
    };
    let cache = webview
        .path()
        .app_cache_dir()
        .map_err(|_| "无法访问更新缓存。")?
        .join("signed-updates");
    let path = package.path(&cache);
    let bytes = download(
        package,
        &cache,
        &checked.route,
        &checked.cancel,
        |progress| {
            if on_progress.send(progress).is_err() {
                checked.cancel.cancel()
            }
        },
    )
    .await?;
    *verified = Some(bytes);
    let _ = tokio::fs::remove_file(path).await;
    Ok(())
}

#[tauri::command]
pub(crate) async fn update_install(webview: Webview, rid: ResourceId) -> Result<(), String> {
    let checked = candidate(&webview, rid)?;
    let bytes = checked
        .verified
        .try_lock()
        .map_err(|_| "更新包仍在下载。")?
        .take()
        .ok_or("更新包尚未通过签名验证。")?;
    tauri::async_runtime::spawn_blocking(move || {
        if checked.cancel.is_cancelled() {
            return Err(download::STOPPED.to_string());
        }
        // Install precisely the verified buffer. Nothing is re-read from disk.
        checked
            .update
            .install(bytes)
            .map_err(|_| "请检查应用目录权限和剩余空间，或打开手动下载页。".to_string())
    })
    .await
    .map_err(|_| "安装任务未完成。".to_string())?
}
