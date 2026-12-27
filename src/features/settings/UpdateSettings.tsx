import { DownloadCloud, ExternalLink, RefreshCw } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import {
  check,
  type DownloadEvent,
  type Update,
} from "@tauri-apps/plugin-updater";
import { api } from "../../lib/api";
import { errorMessage } from "../../lib/format";
import { editorHasPendingWork } from "../../lib/editor-lifecycle";
import { settingsHavePendingWork } from "../../lib/settings-lifecycle";
import { hasActiveTransfers } from "../../lib/transfer-sync";
import { latestReleaseUrl } from "./feedback-links";

type UpdateState =
  | { status: "idle"; message: string }
  | { status: "checking"; message: string }
  | { status: "available"; message: string; update: Update }
  | {
      status: "downloading";
      message: string;
      update: Update;
      received: number;
      total: number | null;
    }
  | { status: "current"; message: string }
  | { status: "error"; message: string };

const candidateChannelMessage =
  "当前开发构建未配置更新通道。GitHub 发布包支持签名的一键更新。";

function pendingWork() {
  if (hasActiveTransfers())
    return "还有未完成的传输任务，请完成或取消传输后再更新。";
  if (editorHasPendingWork()) return "远程文件有未保存的修改，请保存后再更新。";
  if (settingsHavePendingWork())
    return "设置尚未保存，请先保存或放弃修改后再更新。";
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
  const updateRef = useRef<Update | null>(null);
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      void updateRef.current?.close().catch(() => undefined);
      updateRef.current = null;
    };
  }, []);

  const checkNow = async () => {
    if (!api.isDesktop()) {
      setState({
        status: "error",
        message: "更新检查仅在 CNshell 桌面版中可用。",
      });
      return;
    }
    setState({ status: "checking", message: "正在安全检查更新…" });
    try {
      await updateRef.current?.close();
      updateRef.current = null;
      const update = await check({ timeout: 15_000 });
      if (!mounted.current) {
        await update?.close();
        return;
      }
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
      const message = errorMessage(reason);
      if (message.toLowerCase().includes("endpoints"))
        setState({ status: "idle", message: candidateChannelMessage });
      else {
        const friendlyMessage =
          message.includes("sending request") ||
          message.includes("raw.githubusercontent.com")
            ? "无法连接自动更新服务，请检查网络后重试，或打开手动下载页。"
            : `更新检查失败：${message}`;
        setState({ status: "error", message: friendlyMessage });
        onError(friendlyMessage);
      }
    }
  };

  const install = async (update: Update) => {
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
    let received = 0,
      total: number | null = null;
    setState({
      status: "downloading",
      update,
      message: "正在下载并验证签名更新…",
      received,
      total,
    });
    try {
      await update.download(
        (event: DownloadEvent) => {
          if (event.event === "Started")
            total = event.data.contentLength ?? null;
          if (event.event === "Progress") received += event.data.chunkLength;
          setState({
            status: "downloading",
            update,
            message: "正在下载并验证签名更新…",
            received,
            total,
          });
        },
        { timeout: 120_000 },
      );
      if (updateRef.current !== update) return;
      const blocked = pendingWork();
      if (blocked) throw new Error(blocked);
      await saveForUpdate?.();
      if (updateRef.current !== update) return;
      const changed = pendingWork();
      if (changed) throw new Error(changed);
      await update.install();
      updateRef.current = null;
      await update.close().catch(() => undefined);
      setState({
        status: "current",
        message: "更新已安装。请退出并重新启动 CNshell。",
      });
    } catch (reason) {
      if (updateRef.current !== update) return;
      updateRef.current = null;
      await update.close().catch(() => undefined);
      const message = `更新安装失败，当前版本保持可用：${errorMessage(reason)}`;
      setState({ status: "error", message });
      onError(message);
    }
  };

  const openDownloads = () =>
    api
      .openExternal(latestReleaseUrl)
      .catch((error) => onError(errorMessage(error)));
  const busy = state.status === "checking" || state.status === "downloading";
  return (
    <section>
      <h3>
        <DownloadCloud size={16} />
        软件更新
      </h3>
      <p className="muted-copy" role="status">
        {state.message}
      </p>
      {state.status === "available" && state.update.body && (
        <details>
          <summary>查看发布说明</summary>
          <pre className="release-notes">{state.update.body}</pre>
        </details>
      )}
      {state.status === "downloading" &&
        (state.total ? (
          <progress
            aria-label="更新下载进度"
            max={state.total}
            value={state.received}
          >
            {state.received}
          </progress>
        ) : (
          <progress aria-label="更新下载进度" />
        ))}
      <div className="backup-actions">
        <button
          className="button secondary"
          disabled={busy}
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
        <button
          className="button secondary"
          disabled={busy}
          onClick={() => void openDownloads()}
        >
          <ExternalLink size={14} />
          打开手动下载页
        </button>
      </div>
    </section>
  );
}
