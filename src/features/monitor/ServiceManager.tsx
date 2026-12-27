import { useState, useEffect } from "react";
import { api } from "../../lib/api";
import { errorMessage } from "../../lib/format";
import { useAppStore } from "../../store/app-store";

const actions = {
  logs: "最近日志",
  start: "启动",
  stop: "停止",
  restart: "重启",
  enable: "开机启动",
  disable: "取消自启",
} as const;
type Action = keyof typeof actions;
export function ServiceManager({
  sessionId,
  hostname,
}: {
  sessionId: string;
  hostname: string;
}) {
  const [units, setUnits] = useState<
    Awaited<ReturnType<typeof api.serviceList>>
  >([]);
  const [revision, refresh] = useState(0),
    [loading, setLoading] = useState(true),
    [busy, setBusy] = useState(false);
  const [text, setText] = useState(""),
    [filter, setFilter] = useState(""),
    [selected, select] = useState(""),
    [message, setMessage] = useState(""),
    [error, setError] = useState("");
  const session = useAppStore((s) =>
    s.sessions.find((t) => t.id === sessionId),
  );
  const online = session?.status === "online";
  useEffect(() => {
    if (!online) return;
    let live = true;
    setLoading(true);
    setError("");
    void api
      .serviceList(sessionId)
      .then((items) => {
        if (live) setUnits(items);
      })
      .catch((e) => {
        if (live) {
          setUnits([]);
          setError(errorMessage(e));
        }
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [online, sessionId, revision]);
  const needle = text.trim().toLowerCase();
  const matches = units.filter(
    (u) =>
      (!filter || filter === u.active || filter === u.enabled) &&
      (u.name + " " + u.description).toLowerCase().includes(needle),
  );
  const unit = matches.find((u) => u.name === selected);
  async function run(action: Action) {
    if (!online || busy || loading || !unit) return;
    if (
      action !== "logs" &&
      !confirm(
        "主机 " +
          hostname +
          "（" +
          session?.title +
          "）\n服务 " +
          unit.name +
          "\n确认" +
          actions[action] +
          "？操作可能中断连接或影响业务，仅使用当前账号权限。",
      )
    )
      return;
    setBusy(true);
    setError("");
    setMessage("");
    try {
      const result = await api.serviceAction(sessionId, unit.name, action);
      setMessage(
        unit.name +
          " · " +
          actions[action] +
          "\n" +
          (result || (action === "logs" ? "无可见记录" : "操作已完成")),
      );
      if (action !== "logs") refresh((r) => r + 1);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="ops services">
      <div className="ops-row">
        <strong>{hostname} · systemd</strong>
        <button
          disabled={loading || busy || !online}
          onClick={() => refresh((v) => v + 1)}
        >
          刷新列表
        </button>
        <input
          type="search"
          placeholder="服务名或描述"
          aria-label="搜索服务"
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
        <select
          aria-label="服务状态"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        >
          <option value="">全部状态</option>
          <option value="active">运行中</option>
          <option value="failed">失败</option>
          <option value="inactive">未运行</option>
          <option value="enabled">已启用</option>
          <option value="disabled">已禁用</option>
        </select>
      </div>
      {!online ? (
        <p>连接已断开，服务操作已停用。</p>
      ) : loading ? (
        <p>正在读取服务…</p>
      ) : (
        <>
          <select
            disabled={busy}
            aria-label="选择系统服务"
            value={unit?.name ?? ""}
            onChange={(e) => {
              select(e.target.value);
              setMessage("");
              setError("");
            }}
          >
            <option value="">选择服务（{matches.length}）</option>
            {matches.map((u) => (
              <option key={u.name} value={u.name}>
                {u.name} · {u.active} / {u.sub} · {u.enabled}
              </option>
            ))}
          </select>
          {unit && (
            <>
              <p>
                {unit.description} · {unit.name}
              </p>
              <div className="ops-row">
                {(Object.keys(actions) as Action[]).map((a) => (
                  <button key={a} disabled={busy} onClick={() => void run(a)}>
                    {actions[a]}
                  </button>
                ))}
              </div>
            </>
          )}
        </>
      )}
      {error && <p role="alert">{error}</p>}
      {message && <pre className="ops-scroll">{message}</pre>}
    </div>
  );
}
