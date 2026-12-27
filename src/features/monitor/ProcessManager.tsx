import { MoreHorizontal, Search, Send, TriangleAlert } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api } from "../../lib/api";
import { errorMessage } from "../../lib/format";
import type { ProcessInfo } from "../../types";
import "./MonitorTools.css";
import "./ProcessManager.css";

export function ProcessList({
  sessionId,
  interval,
  onError,
}: {
  sessionId: string;
  interval: number;
  onError: (message: string) => void;
}) {
  const [processes, setProcesses] = useState<ProcessInfo[] | null>(null);
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);
  const refresh = async () => {
    setRevision((n) => n + 1);
  };
  useEffect(() => {
    let disposed = false;
    let timer: number | undefined;
    const load = async () => {
      try {
        const items = await api.monitorProcessList(sessionId);
        if (disposed) return;
        setProcesses(items);
        setError("");
        timer = window.setTimeout(load, Math.max(interval, 5000));
      } catch (reason) {
        if (!disposed) setError(errorMessage(reason));
      }
    };
    setError("");
    setProcesses(null);
    void load();
    return () => {
      disposed = true;
      window.clearTimeout(timer);
    };
  }, [sessionId, interval, revision]);
  if (error)
    return (
      <div className="empty-files" role="alert">
        {error}
        <button className="button secondary" onClick={refresh}>
          重试
        </button>
      </div>
    );
  if (!processes) return <div className="loading-state">读取进程列表…</div>;
  return (
    <ProcessManager
      processes={processes}
      sessionId={sessionId}
      onError={onError}
      onRefresh={refresh}
    />
  );
}

export function ProcessManager({
  sessionId,
  processes,
  onRefresh,
  onError,
}: {
  sessionId: string;
  processes: ProcessInfo[];
  onRefresh: () => Promise<void>;
  onError: (message: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<"cpu" | "memory">("cpu");
  const [busy, setBusy] = useState<number | null>(null);
  const [menuPid, setMenuPid] = useState<number | null>(null);
  const filtered = useMemo(
    () =>
      processes
        .filter((process) =>
          `${process.pid} ${process.user} ${process.command}`
            .toLocaleLowerCase("zh-CN")
            .includes(query.toLocaleLowerCase("zh-CN")),
        )
        .sort((a, b) =>
          sort === "cpu"
            ? b.cpuPercent - a.cpuPercent
            : b.memoryPercent - a.memoryPercent,
        ),
    [processes, query, sort],
  );
  useEffect(() => {
    if (menuPid === null) return;
    const close = (event: PointerEvent) => {
      if (
        !(event.target as Element | null)?.closest(
          `[data-process-menu="${menuPid}"]`,
        )
      )
        setMenuPid(null);
    };
    const key = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMenuPid(null);
    };
    document.addEventListener("pointerdown", close);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("pointerdown", close);
      document.removeEventListener("keydown", key);
    };
  }, [menuPid]);
  const [page, setPage] = useState(0);
  const pageSize = 100;
  const pages = Math.max(1, Math.ceil(filtered.length / pageSize));
  const current = Math.min(pages - 1, page);
  const send = async (
    process: ProcessInfo,
    signal: "TERM" | "HUP" | "KILL",
  ) => {
    setMenuPid(null);
    if (
      !confirm(
        `向以下进程发送 ${signal}？\n\nPID ${process.pid}\n${process.command}`,
      )
    )
      return;
    setBusy(process.pid);
    try {
      await api.signalProcess(sessionId, process, signal);
      await onRefresh();
    } catch (reason) {
      onError(errorMessage(reason));
    } finally {
      setBusy(null);
    }
  };
  return (
    <div className="process-manager">
      <label className="process-search">
        <Search size={14} />
        <input
          data-modal-initial-focus
          value={query}
          onChange={(event) => {
            setPage(0);
            setQuery(event.target.value);
          }}
          placeholder="按 PID、用户或完整命令搜索"
          aria-label="搜索进程"
        />
        <span>
          {filtered.length}/{processes.length}
        </span>
      </label>
      <div className="process-table">
        <header>
          <span>PID</span>
          <span>用户</span>
          <span>完整命令</span>
          <button
            className={sort === "memory" ? "active" : ""}
            onClick={() => {
              setPage(0);
              setSort("memory");
            }}
          >
            内存 %
          </button>
          <button
            className={sort === "cpu" ? "active" : ""}
            onClick={() => {
              setPage(0);
              setSort("cpu");
            }}
          >
            CPU %
          </button>
          <span>操作</span>
        </header>
        {filtered
          .slice(current * pageSize, (current + 1) * pageSize)
          .map((process) => (
            <div key={`${process.pid}-${process.startedAt}`}>
              <code>{process.pid}</code>
              <span>{process.user}</span>
              <span title={`${process.startedAt}\n${process.command}`}>
                {process.command}
              </span>
              <code>{process.memoryPercent.toFixed(1)}</code>
              <code>{process.cpuPercent.toFixed(1)}</code>
              <span className="process-actions" data-process-menu={process.pid}>
                <button
                  className="process-menu-trigger"
                  aria-label={`进程 ${process.pid} 操作`}
                  aria-haspopup="menu"
                  aria-expanded={menuPid === process.pid}
                  disabled={busy === process.pid}
                  onClick={() =>
                    setMenuPid((current) =>
                      current === process.pid ? null : process.pid,
                    )
                  }
                >
                  <MoreHorizontal size={15} />
                </button>
                {menuPid === process.pid && (
                  <span className="process-signal-menu" role="menu">
                    <button
                      role="menuitem"
                      onClick={() => void send(process, "TERM")}
                      title="请求正常终止"
                    >
                      <Send size={11} />
                      正常终止（TERM）
                    </button>
                    <button
                      role="menuitem"
                      onClick={() => void send(process, "HUP")}
                      title="请求重新加载"
                    >
                      重新加载（HUP）
                    </button>
                    <button
                      role="menuitem"
                      className="danger"
                      onClick={() => void send(process, "KILL")}
                      title="强制终止"
                    >
                      <TriangleAlert size={11} />
                      强制终止（KILL）
                    </button>
                  </span>
                )}
              </span>
            </div>
          ))}
      </div>
      {pages > 1 && (
        <div className="process-pages">
          <button
            className="mini-button"
            disabled={!current}
            onClick={() => setPage(current - 1)}
          >
            上一页
          </button>
          <span>
            {current + 1} / {pages}
          </span>
          <button
            className="mini-button"
            disabled={current + 1 >= pages}
            onClick={() => setPage(current + 1)}
          >
            下一页
          </button>
        </div>
      )}
    </div>
  );
}
