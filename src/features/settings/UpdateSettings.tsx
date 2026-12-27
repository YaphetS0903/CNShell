import { DownloadCloud, ExternalLink, Pause, RefreshCw } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { errorMessage, formatBytes } from "../../lib/format";
import { editorHasPendingWork } from "../../lib/editor-lifecycle";
import { settingsHavePendingWork } from "../../lib/settings-lifecycle";
import { hasActiveTransfers } from "../../lib/transfer-sync";
import { latestReleaseUrl } from "./feedback-links";
import {
  check,
  type Candidate,
  type DownloadProgress,
  type UpdateNetwork,
} from "./update-client";
import "./UpdateSettings.css";

type UpdateState =
  | {
      status: "idle" | "checking" | "current" | "error" | "installing";
      message: string;
    }
  | { status: "available"; message: string; update: Candidate }
  | {
      status: "downloading";
      message: string;
      progress?: DownloadProgress;
      speed?: number;
    };

const preference = "cnshell.update-network.v1";
function loadNetwork(): UpdateNetwork {
  try {
    const saved = JSON.parse(localStorage.getItem(preference) ?? "null");
    if (saved?.mode === "direct") return { mode: "direct" };
    if (
      (saved?.mode === "http" || saved?.mode === "socks") &&
      Number.isInteger(saved.port) &&
      saved.port > 0 &&
      saved.port <= 65535
    )
      return { mode: saved.mode, port: saved.port };
  } catch {
    /* Keep updates available even if storage is disabled. */
  }
  return { mode: "system" };
}

const candidateChannelMessage =
  "当前开发构建未配置更新通道。GitHub 发布包支持签名的一键更新。";

function pendingWork() {
  if (hasActiveTransfers())
    return "还有未完成的传输任务，请完成或取消传输后再更新。";
  if (editorHasPendingWork()) return "远程文件有未保存的修改，请保存后再更新。";
  if (settingsHavePendingWork())
    return "设置尚未保存，请先保存或放弃修改后再更新。";
}

function progressMessage(p: DownloadProgress) {
  if (p.phase === "verifying") return "下载完成，正在验证签名…";
  if (p.phase === "retrying")
    return `连接中断，准备通过 ${p.source} 重试（第 ${p.attempt} 次尝试）…`;
  if (p.phase === "connecting")
    return p.received ? "正在恢复下载…" : "正在连接下载服务…";
  return `正在通过 ${p.source} 下载${p.attempt > 1 ? `（第 ${p.attempt} 次尝试）` : ""}`;
}

function Meter({
  progress: p,
  speed,
}: {
  progress: DownloadProgress;
  speed?: number;
}) {
  const eta =
    p.total && speed && p.received < p.total
      ? Math.ceil((p.total - p.received) / speed)
      : 0;
  return (
    <div className="update-meter">
      <progress
        aria-label="更新下载进度"
        max={p.total ?? undefined}
        value={p.total ? p.received : undefined}
      />
      <div>
        <span>
          {formatBytes(p.received)}
          {p.total
            ? ` / ${formatBytes(p.total)} · ${Math.floor((100 * p.received) / p.total)}%`
            : ""}
        </span>
        {speed && p.phase === "downloading" ? (
          <span>
            {formatBytes(speed)}/s
            {eta > 0
              ? ` · 约剩 ${eta >= 60 ? Math.ceil(eta / 60) + " 分钟" : eta + " 秒"}`
              : ""}
          </span>
        ) : null}
      </div>
    </div>
  );
}

export function UpdateSettings({
  onError,
  saveForUpdate,
}: {
  onError: (message: string) => void;
  saveForUpdate?: () => Promise<void>;
}) {
  const [state, setState] = useState<UpdateState>({
    status: "idle",
    message: "点击“检查更新”获取最新版本。",
  });
  const [network, setNetwork] = useState(loadNetwork);
  const [route, setRoute] = useState("");
  const updateRef = useRef<Candidate | null>(null);
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      void updateRef.current?.close().catch(() => undefined);
      updateRef.current = null;
    };
  }, []);
  const manual = "port" in network;
  const valid =
    !manual ||
    (Number.isInteger(network.port) &&
      network.port > 0 &&
      network.port <= 65535);
  const busy = ["checking", "downloading", "installing"].includes(state.status);

  const changeNetwork = (next: UpdateNetwork) => {
    const previous = updateRef.current;
    updateRef.current = null;
    void previous?.close().catch(() => undefined);
    setNetwork(next);
    setRoute("");
    setState({ status: "idle", message: "更新网络已更改，请重新检查更新。" });
    try {
      if (
        !("port" in next) ||
        (Number.isInteger(next.port) && next.port > 0 && next.port <= 65535)
      )
        localStorage.setItem(preference, JSON.stringify(next));
    } catch {
      /* The selection still applies in this window. */
    }
  };

  const checkNow = async () => {
    if (!api.isDesktop()) {
      setState({
        status: "error",
        message: "更新检查仅在 CNshell 桌面版中可用。",
      });
      return;
    }
    setRoute("");
    setState({ status: "checking", message: "正在安全检查更新…" });
    const previous = updateRef.current;
    updateRef.current = null;
    await previous?.close().catch(() => undefined);
    if (!mounted.current) return;
    try {
      const result = await check(network);
      const update = result.update;
      if (!mounted.current) {
        await update?.close();
        return;
      }
      setRoute(result.route);
      if (!update) {
        setState({ status: "current", message: "当前已是最新版本。" });
        return;
      }
      updateRef.current = update;
      setState({
        status: "available",
        update,
        message: `发现 CNshell ${update.version}（当前 ${update.currentVersion}）`,
      });
    } catch (reason) {
      if (!mounted.current) return;
      const message = errorMessage(reason);
      if (message.toLowerCase().includes("endpoints")) {
        setState({ status: "idle", message: candidateChannelMessage });
        return;
      }
      const friendly = /sending request|raw\.githubusercontent\.com/.test(
        message,
      )
        ? "无法连接自动更新服务，请检查网络后重试，或打开手动下载页。"
        : `更新检查失败：${message}`;
      setState({ status: "error", message: friendly });
      onError(friendly);
    }
  };

  const pause = () => {
    const update = updateRef.current;
    updateRef.current = null;
    void update?.close().catch(() => undefined);
    setState({
      status: "idle",
      message: "已暂停。重新检查更新并确认后，将继续下载同一更新包。",
    });
  };

  const install = async (update: Candidate) => {
    const pending = pendingWork();
    if (pending) {
      setState({ status: "available", update, message: pending });
      onError(pending);
      return;
    }
    if (
      !confirm(
        `下载并安装 CNshell ${update.version}？安装时应用可能自动退出，请先保存工作。`,
      )
    )
      return;
    let stage: "下载" | "准备" | "安装" = "下载";
    let sample: { time: number; bytes: number; attempt: number } | undefined;
    let speed: number | undefined;
    setState({ status: "downloading", message: "正在连接下载服务…" });
    try {
      await update.download((p) => {
        if (updateRef.current !== update || stage !== "下载") return;
        const time = performance.now();
        if (
          !sample ||
          sample.attempt !== p.attempt ||
          p.received < sample.bytes
        ) {
          sample = { time, bytes: p.received, attempt: p.attempt };
          speed = undefined;
        } else if (time - sample.time >= 600) {
          speed = ((p.received - sample.bytes) * 1000) / (time - sample.time);
          sample = { time, bytes: p.received, attempt: p.attempt };
        }
        setState({
          status: "downloading",
          message: progressMessage(p),
          progress: p,
          speed,
        });
      });
      if (updateRef.current !== update) return;
      stage = "准备";
      setState({
        status: "installing",
        message: "签名已验证，正在保存工作区…",
      });
      const blocked = pendingWork();
      if (blocked) throw new Error(blocked);
      await saveForUpdate?.();
      if (updateRef.current !== update) return;
      const changed = pendingWork();
      if (changed) throw new Error(changed);
      stage = "安装";
      setState({ status: "installing", message: "正在安装更新，请勿退出…" });
      await update.install();
      if (updateRef.current === update)
        setState({
          status: "current",
          message: "更新已安装。请退出并重新启动 CNshell。",
        });
    } catch (reason) {
      if (updateRef.current !== update) return;
      const message = `更新${stage}失败，当前版本保持可用：${errorMessage(reason)}`;
      setState({ status: "error", message });
      onError(message);
    } finally {
      if (updateRef.current === update) {
        updateRef.current = null;
        await update.close().catch(() => undefined);
      }
    }
  };

  return (
    <section>
      <h3>
        <DownloadCloud size={16} />
        软件更新
      </h3>
      <div className="update-network">
        <label>
          更新代理
          <select
            disabled={busy}
            value={network.mode}
            onChange={(e) => {
              const mode = e.target.value as UpdateNetwork["mode"];
              changeNetwork(
                mode === "http" || mode === "socks"
                  ? { mode, port: manual ? network.port : 0 }
                  : { mode },
              );
            }}
          >
            <option value="system">跟随系统</option>
            <option value="http">本机 HTTP 代理</option>
            <option value="socks">本机 SOCKS5 代理</option>
            <option value="direct">直连</option>
          </select>
        </label>
        {manual && (
          <label>
            本机端口（127.0.0.1）
            <input
              disabled={busy}
              type="number"
              min="1"
              max="65535"
              aria-invalid={!valid}
              placeholder="代理软件监听端口"
              value={network.port || ""}
              onChange={(e) =>
                changeNetwork({ ...network, port: Number(e.target.value) })
              }
            />
          </label>
        )}
      </div>
      <p className="muted-copy">
        {!valid
          ? "请输入 1 至 65535 之间的端口。"
          : route
            ? `本次更新网络 · ${route}`
            : network.mode === "system"
              ? "仅影响软件更新。优先使用代理环境变量，再读取系统代理。"
              : "仅用于检查版本和下载更新包，不改变 SSH 连接。"}
      </p>
      <p className="muted-copy" role="status">
        {state.message}
      </p>
      {state.status === "available" && state.update.body && (
        <details>
          <summary>查看发布说明</summary>
          <pre className="release-notes">{state.update.body}</pre>
        </details>
      )}
      {state.status === "downloading" && state.progress && (
        <Meter progress={state.progress} speed={state.speed} />
      )}
      <div className="backup-actions">
        <button
          className="button secondary"
          disabled={busy || !valid}
          onClick={() => void checkNow()}
        >
          <RefreshCw
            size={14}
            className={state.status === "checking" ? "spin" : undefined}
          />
          检查更新
        </button>
        {state.status === "available" && (
          <button
            className="button primary"
            onClick={() => void install(state.update)}
          >
            <DownloadCloud size={14} />
            下载并安装 {state.update.version}
          </button>
        )}
        {state.status === "downloading" &&
          state.progress?.phase !== "verifying" && (
            <button className="button secondary" onClick={pause}>
              <Pause size={14} />
              暂停下载
            </button>
          )}
        <button
          className="button secondary"
          disabled={busy}
          onClick={() =>
            void api
              .openExternal(latestReleaseUrl)
              .catch((error) => onError(errorMessage(error)))
          }
        >
          <ExternalLink size={14} />
          打开手动下载页
        </button>
      </div>
    </section>
  );
}
