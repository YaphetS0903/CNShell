use reqwest::{ClientBuilder, NoProxy, Proxy, Url};
use serde::Deserialize;
use std::time::Duration;

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub(crate) enum Network {
    System,
    Direct,
    Http { port: u16 },
    Socks { port: u16 },
}

#[derive(Clone)]
pub(super) enum Route {
    Environment,
    Direct,
    Proxy(Box<Proxy>, &'static str),
}

impl Route {
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Direct => "直连",
            Self::Environment => "环境变量代理",
            Self::Proxy(_, label) => label,
        }
    }

    pub(super) fn configure(&self, builder: ClientBuilder) -> ClientBuilder {
        let builder = builder
            .https_only(true)
            .connect_timeout(Duration::from_secs(15));
        match self {
            Self::Environment => builder,
            Self::Direct => builder.no_proxy(),
            Self::Proxy(proxy, _) => builder.proxy(*proxy.clone()),
        }
    }
}

fn proxy(endpoint: &str, exceptions: &str, label: &'static str) -> Result<Route, String> {
    let invalid = "更新代理地址无效，请检查系统代理或手动选择本机端口。";
    let url = Url::parse(endpoint).map_err(|_| invalid)?;
    if !matches!(url.scheme(), "http" | "https" | "socks5h")
        || url.host().is_none()
        || url.port_or_known_default().is_none_or(|p| p == 0)
        || !url.username().is_empty()
        || url.password().is_some()
        || !matches!(url.path(), "" | "/")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid.into());
    }
    let proxy = Proxy::all(url)
        .map_err(|_| invalid)?
        .no_proxy(NoProxy::from_string(&exceptions.replace("*.", ".")));
    Ok(Route::Proxy(Box::new(proxy), label))
}

impl Network {
    pub(super) async fn resolve(self) -> Result<Route, String> {
        match self {
            Self::Direct => Ok(Route::Direct),
            Self::Http { port } => proxy(&format!("http://127.0.0.1:{port}"), "", "本机 HTTP 代理"),
            Self::Socks { port } => proxy(
                &format!("socks5h://127.0.0.1:{port}"),
                "",
                "本机 SOCKS5 代理",
            ),
            Self::System => {
                if ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
                    .iter()
                    .any(|name| std::env::var_os(name).is_some_and(|s| !s.is_empty()))
                {
                    return Ok(Route::Environment);
                }
                system_route().await
            }
        }
    }
}

const PROXY_ERROR: &str = "无法读取系统代理。请检查网络，或手动选择本机代理或直连。";
const PAC_ERROR: &str = "暂不解析自动代理脚本（PAC），请手动选择本机代理或直连。";

#[cfg(target_os = "macos")]
async fn system_route() -> Result<Route, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(4),
        tokio::process::Command::new("/usr/sbin/scutil")
            .arg("--proxy")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| PROXY_ERROR)?
    .map_err(|_| PROXY_ERROR)?;
    if !output.status.success() {
        return Err(PROXY_ERROR.into());
    }
    mac_route(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(any(target_os = "macos", test))]
fn mac_route(text: &str) -> Result<Route, String> {
    let mut fields = std::collections::HashMap::new();
    let mut exceptions = vec![];
    let mut in_exceptions = false;
    for line in text.lines() {
        if line.trim() == "}" {
            in_exceptions = false;
        }
        let Some((name, value)) = line.trim().split_once(" : ") else {
            continue;
        };
        if name == "ExceptionsList" {
            in_exceptions = true;
        } else if in_exceptions {
            exceptions.push(value);
        } else {
            fields.insert(name, value);
        }
    }
    let get = |key: &str| fields.get(key).copied().unwrap_or_default();
    for (enabled, host, port, scheme, label) in [
        (
            "HTTPSEnable",
            "HTTPSProxy",
            "HTTPSPort",
            "http",
            "系统 HTTPS 代理",
        ),
        (
            "SOCKSEnable",
            "SOCKSProxy",
            "SOCKSPort",
            "socks5h",
            "系统 SOCKS5 代理",
        ),
    ] {
        if get(enabled) == "1" {
            let host = get(host);
            let port = get(port).parse::<u16>().map_err(|_| PROXY_ERROR)?;
            let host = if host.contains(':') && !host.starts_with('[') {
                format!("[{host}]")
            } else {
                host.to_string()
            };
            return proxy(
                &format!("{scheme}://{host}:{port}"),
                &exceptions.join(","),
                label,
            );
        }
    }
    if get("ProxyAutoConfigEnable") == "1" || get("ProxyAutoDiscoveryEnable") == "1" {
        return Err(PAC_ERROR.into());
    }
    Ok(Route::Direct)
}

#[cfg(any(windows, test))]
fn windows_route(server: &str, bypass: &str, pac: bool) -> Result<Route, String> {
    let entries = server
        .split([';', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let selected = entries
        .clone()
        .find_map(|s| {
            s.split_once('=')
                .filter(|(k, _)| k.eq_ignore_ascii_case("https"))
                .map(|(_, v)| v)
        })
        .or_else(|| entries.clone().find(|s| !s.contains('=')));
    let socks = entries.clone().find_map(|s| {
        s.split_once('=')
            .filter(|(k, _)| k.eq_ignore_ascii_case("socks"))
            .map(|(_, v)| v)
    });
    let Some(host) = selected.or(socks) else {
        return if pac {
            Err(PAC_ERROR.into())
        } else {
            Ok(Route::Direct)
        };
    };
    let scheme = if selected.is_some() {
        "http"
    } else {
        "socks5h"
    };
    let endpoint = if host.contains("://") {
        host.to_string()
    } else {
        format!("{scheme}://{host}")
    };
    proxy(&endpoint, &bypass.replace(';', ","), "系统代理")
}

#[cfg(windows)]
async fn system_route() -> Result<Route, String> {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        Networking::WinHttp::{
            WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WinHttpGetIEProxyConfigForCurrentUser,
        },
    };
    let mut config = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // WinHTTP returns owned, NUL-terminated UTF-16 strings. Free every non-null one once.
    unsafe {
        if WinHttpGetIEProxyConfigForCurrentUser(&mut config) == 0 {
            return if std::io::Error::last_os_error().kind() == std::io::ErrorKind::NotFound {
                Ok(Route::Direct)
            } else {
                Err(PROXY_ERROR.into())
            };
        }
        let take = |ptr: *mut u16| {
            if ptr.is_null() {
                return String::new();
            }
            let mut len = 0;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let value = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            GlobalFree(ptr.cast());
            value
        };
        let server = take(config.lpszProxy);
        let bypass = take(config.lpszProxyBypass);
        let pac = take(config.lpszAutoConfigUrl);
        windows_route(&server, &bypass, !pac.is_empty())
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
async fn system_route() -> Result<Route, String> {
    Ok(Route::Direct)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_apple_system_proxies() {
        let config = "ExceptionsList : <array> {\n0 : *.local\n}\nHTTPSEnable : 1\nHTTPSProxy : 127.0.0.1\nHTTPSPort : 7890\nSOCKSEnable : 1\nSOCKSProxy : 127.0.0.1\nSOCKSPort : 7891";
        assert_eq!(mac_route(config).unwrap().label(), "系统 HTTPS 代理");
        assert_eq!(
            mac_route(&config.replace("HTTPSEnable : 1", "HTTPSEnable : 0"))
                .unwrap()
                .label(),
            "系统 SOCKS5 代理"
        );
        assert!(mac_route("ProxyAutoConfigEnable : 1").is_err());
        assert!(mac_route("HTTPSEnable : 1").is_err());
    }
    #[test]
    fn parses_windows_system_proxies() {
        for proxy in [
            "localhost:7890",
            "http=bad;https=127.0.0.1:7890",
            "socks=127.0.0.1:1080",
        ] {
            assert_eq!(
                windows_route(proxy, "localhost;*.local", false)
                    .unwrap()
                    .label(),
                "系统代理"
            );
        }
        assert!(windows_route("", "", true).is_err());
        assert_eq!(windows_route("", "", false).unwrap().label(), "直连");
    }
    #[tokio::test]
    async fn manual_routes_are_local_only() {
        assert!(Network::Http { port: 0 }.resolve().await.is_err());
        assert!(Network::Socks { port: 1080 }.resolve().await.is_ok());
        assert!(proxy("http://user:secret@localhost:8888", "", "test").is_err());
    }
}
