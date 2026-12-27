import { useShallow } from "zustand/react/shallow";
import {
  Ban,
  CheckCircle2,
  DownloadCloud,
  LoaderCircle,
  Pause,
  Play,
  RotateCcw,
  UploadCloud,
} from "lucide-react";
import { useMemo, useState } from "react";
import { api } from "../../lib/api";
import { IconButton } from "../../components/IconButton";
import { useAppStore } from "../../store/app-store";
import { errorMessage, formatBytes } from "../../lib/format";
import { localPathName } from "../../lib/local-path";
import type { TransferTask, TransferStatus } from "../../types";
import { friendlyTransferError } from "../../lib/transfer-errors";
import "./TransferQueue.css";

type TransferFilter = "all" | "active" | "failed" | "completed";

export function TransferQueue() {
  const {
    transfers,
    transferMetrics,
    connections,
    sessions,
    addTransfer,
    setError,
  } = useAppStore(
    useShallow((state) => ({
      transfers: state.transfers,
      transferMetrics: state.transferMetrics,
      sessions: state.sessions,
      connections: state.connections,
      addTransfer: state.addTransfer,
      setError: state.setError,
    })),
  );
  const [limit, setLimit] = useState(60);
  const [statusFilter, setStatusFilter] = useState<TransferFilter>("all");
  const [sessionFilter, setSessionFilter] = useState("all");
  const sessionOptions = useMemo(() => {
    const names = new Map(connections.map((item) => [item.id, item.name]));
    const labels = new Map(sessions.map((item) => [item.id, item.title]));
    const result = new Map<string, string>();
    for (const task of transfers) {
      if (result.has(task.sessionId)) continue;
      const name = task.connectionId && names.get(task.connectionId);
      result.set(
        task.sessionId,
        labels.get(task.sessionId) ??
          (name ? name + "（上次会话）" : "已结束的连接 " + (result.size + 1)),
      );
    }
    return [...result].map(([sessionId, label]) => ({ sessionId, label }));
  }, [connections, sessions, transfers]);
  const retry = async (task: TransferTask) => {
    const online = sessions.filter(
      (s) =>
        s.status === "online" &&
        (s.sessionType === "terminal" || s.sessionType === "mosh"),
    );
    const original = online.find((s) => s.id === task.sessionId);
    const replacement =
      original ?? online.find((s) => s.connectionId === task.connectionId);
    if (!replacement) {
      const name = connections.find((c) => c.id === task.connectionId)?.name;
      setError(
        task.connectionId
          ? "请先重新连接" +
              (name ? "“" + name + "”" : "原服务器") +
              "，再重试传输。"
          : "旧任务没有记录连接信息，请重新选择文件发起传输。",
      );
      return;
    }
    if (
      !original &&
      !confirm(
        "通过“" +
          replacement.title +
          "”的新会话重新传输？\n" +
          task.source +
          " → " +
          task.destination +
          (task.conflictPolicy === "overwrite" ? "\n同名文件将被覆盖。" : ""),
      )
    )
      return;
    try {
      addTransfer(await api.retryTransfer(task.id, replacement.id));
      if (sessionFilter === task.sessionId) setSessionFilter(replacement.id);
      if (statusFilter === "failed") setStatusFilter("active");
      setLimit(60);
    } catch (error) {
      setError(errorMessage(error));
    }
  };
  const counts = useMemo(
    () => ({
      all: transfers.length,
      active: transfers.filter((task) =>
        ["queued", "running", "paused"].includes(task.status),
      ).length,
      failed: transfers.filter((task) => task.status === "failed").length,
      completed: transfers.filter((task) => task.status === "completed").length,
    }),
    [transfers],
  );
  const visibleTransfers = useMemo(() => {
    const active: TransferTask[] = [],
      history: TransferTask[] = [];
    for (const task of transfers) {
      if (
        !matchesTransferStatus(task.status, statusFilter) ||
        (sessionFilter !== "all" && task.sessionId !== sessionFilter)
      )
        continue;
      if (matchesTransferStatus(task.status, "active")) active.push(task);
      else history.push(task);
    }
    return active.concat(history);
  }, [sessionFilter, statusFilter, transfers]);
  return (
    <div className="transfer-queue">
      <div className="transfer-toolbar">
        <div
          className="transfer-status-filters"
          aria-label="按状态筛选传输任务"
        >
          {(["all", "active", "failed", "completed"] as TransferFilter[]).map(
            (filter) => (
              <button
                key={filter}
                type="button"
                aria-pressed={statusFilter === filter}
                onClick={() => {
                  setLimit(60);
                  setStatusFilter(filter);
                }}
              >
                {transferFilterLabel(filter)}
                <span>{counts[filter]}</span>
              </button>
            ),
          )}
        </div>
        <label>
          <span>连接</span>
          <select
            aria-label="按连接筛选传输任务"
            value={sessionFilter}
            onChange={(event) => {
              setLimit(60);
              setSessionFilter(event.target.value);
            }}
          >
            <option value="all">全部连接</option>
            {sessionOptions.map((option) => (
              <option key={option.sessionId} value={option.sessionId}>
                {option.label}
              </option>
            ))}
          </select>
        </label>
      </div>
      <div className="transfer-list">
        {visibleTransfers.some(
          (t) => t.status === "running" || t.status === "paused",
        ) && (
          <div className="ops-row">
            {(["running", "paused"] as const).map((status) => {
              const affected = visibleTransfers.filter(
                (t) => t.status === status,
              );
              return (
                affected.length > 0 && (
                  <button
                    className="mini-button"
                    key={status}
                    onClick={() =>
                      void Promise.allSettled(
                        affected.map((t) =>
                          status === "running"
                            ? api.pauseTransfer(t.id)
                            : api.resumeTransfer(t.id),
                        ),
                      ).then((r) => {
                        const count = r.filter(
                          (x) => x.status === "rejected",
                        ).length;
                        if (count)
                          setError(count + " 个任务未能切换状态，请检查队列");
                      })
                    }
                  >
                    {status === "running" ? "暂停筛选结果" : "继续筛选结果"}（
                    {affected.length}）
                  </button>
                )
              );
            })}
          </div>
        )}
        {visibleTransfers.slice(0, limit).map((task) => {
          const percent = task.totalBytes
            ? Math.min(100, (task.transferredBytes / task.totalBytes) * 100)
            : 0;
          const metric = transferMetrics[task.id];
          return (
            <article className="transfer-task" key={task.id}>
              <span className={`transfer-icon ${task.status}`}>
                {task.direction === "upload" ? (
                  <UploadCloud size={18} />
                ) : (
                  <DownloadCloud size={18} />
                )}
              </span>
              <div className="transfer-copy">
                <strong>{localPathName(task.source)}</strong>
                <span className="transfer-session">
                  {
                    sessionOptions.find(
                      (option) => option.sessionId === task.sessionId,
                    )?.label
                  }
                </span>
                <small>
                  {task.source} → {task.destination}
                </small>
                <div className="transfer-progress">
                  <i style={{ width: `${percent}%` }} />
                </div>
                <small>
                  {formatBytes(task.transferredBytes)} /{" "}
                  {formatBytes(task.totalBytes)} · {statusLabel(task.status)}
                  {task.status === "running" && metric && metric.speed > 0
                    ? ` · ${formatBytes(metric.speed)}/s · 剩余 ${formatDuration(metric.etaSeconds)}`
                    : ""}
                </small>
                {task.error && (
                  <div className="transfer-error">
                    <strong>{friendlyTransferError(task.error)}</strong>
                    {task.status === "failed" && (
                      <small>
                        SFTP
                        重试会读取并核对临时文件，一致时续传，内容变化时重传。SCP
                        从头传输。
                      </small>
                    )}
                    <details>
                      <summary>技术详情</summary>
                      <code>{task.error}</code>
                    </details>
                  </div>
                )}
              </div>
              <div className="transfer-controls">
                {task.status === "running" && (
                  <>
                    <IconButton
                      icon={Pause}
                      label="暂停传输"
                      onClick={() =>
                        api
                          .pauseTransfer(task.id)
                          .catch((error) => setError(String(error)))
                      }
                    />
                    <IconButton
                      icon={Ban}
                      label="取消传输"
                      onClick={() =>
                        api
                          .cancelTransfer(task.id)
                          .catch((error) => setError(String(error)))
                      }
                    />
                  </>
                )}{" "}
                {task.status === "paused" && (
                  <>
                    <IconButton
                      icon={Play}
                      label="继续传输"
                      onClick={() =>
                        api
                          .resumeTransfer(task.id)
                          .catch((error) => setError(String(error)))
                      }
                    />
                    <IconButton
                      icon={Ban}
                      label="取消传输"
                      onClick={() =>
                        api
                          .cancelTransfer(task.id)
                          .catch((error) => setError(String(error)))
                      }
                    />
                  </>
                )}{" "}
                {["failed", "cancelled"].includes(task.status) && (
                  <IconButton
                    icon={RotateCcw}
                    label="重试传输"
                    onClick={() => void retry(task)}
                  />
                )}{" "}
                {task.status === "completed" && (
                  <CheckCircle2 className="success" size={18} />
                )}{" "}
                {task.status === "queued" && (
                  <>
                    <LoaderCircle className="spin" size={18} />
                    <IconButton
                      icon={Ban}
                      label="取消传输"
                      onClick={() =>
                        api
                          .cancelTransfer(task.id)
                          .catch((error) => setError(String(error)))
                      }
                    />
                  </>
                )}
              </div>
            </article>
          );
        })}
        {visibleTransfers.length > limit && (
          <button className="mini-button" onClick={() => setLimit(limit + 60)}>
            显示更多（剩余 {visibleTransfers.length - limit}）
          </button>
        )}
        {!visibleTransfers.length && (
          <div className="empty-files">
            <CheckCircle2 size={28} />
            <span>
              {transfers.length ? "当前筛选下没有传输任务" : "暂无传输任务"}
            </span>
          </div>
        )}
      </div>
    </div>
  );
}

const matchesTransferStatus = (
  status: TransferStatus,
  filter: TransferFilter,
) =>
  filter === "all" ||
  (filter === "active"
    ? ["queued", "running", "paused"].includes(status)
    : status === filter);
const transferFilterLabel = (filter: TransferFilter) =>
  ({ all: "全部", active: "进行中", failed: "失败", completed: "已完成" })[
    filter
  ];

const statusLabel = (status: string) =>
  ({
    queued: "等待中",
    running: "传输中",
    paused: "已暂停",
    completed: "已完成",
    failed: "失败",
    cancelled: "已取消",
  })[status] ?? status;
const formatDuration = (seconds: number | null) =>
  seconds === null
    ? "计算中"
    : seconds < 60
      ? `${Math.ceil(seconds)} 秒`
      : seconds < 3600
        ? `${Math.ceil(seconds / 60)} 分钟`
        : `${Math.floor(seconds / 3600)} 小时 ${Math.ceil((seconds % 3600) / 60)} 分钟`;
