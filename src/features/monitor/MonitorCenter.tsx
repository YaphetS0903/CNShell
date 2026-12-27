import { useState, useEffect } from "react";
import { Modal } from "../../components/Modal";
import { useAppStore } from "../../store/app-store";
import { formatBytes, errorMessage } from "../../lib/format";
import { isLoopbackNetwork, isTemporaryDisk } from "../../lib/runtime-metrics";
import { collect, sampleGroup, useVisible } from "./polling";
import { ServiceManager } from "./ServiceManager";
import type { MonitorSnapshot } from "../../types";

type RecordItem = { last?: MonitorSnapshot; history: number[]; error?: string };
const rate = (n: number | null) =>
  n == null ? "等待采样" : formatBytes(n) + "/s";
function Trend({ history }: { history: number[] }) {
  return (
    <svg
      width="116"
      height="28"
      role="img"
      aria-label={"CPU 趋势，最近 " + history.length + " 次采样"}
    >
      <polyline
        fill="none"
        stroke="currentColor"
        strokeWidth="1.7"
        points={history
          .map((v, i) =>
            [114 - (history.length - i - 1) * 1.9, 26 - v * 0.24].join(","),
          )
          .join(" ")}
      />
    </svg>
  );
}
export default function MonitorCenter({ onClose }: { onClose: () => void }) {
  const sessions = useAppStore((s) => s.sessions);
  const [data, set] = useState<Record<string, RecordItem>>({}),
    [paused, pause] = useState(false),
    [threshold, limit] = useState(90),
    [selected, select] = useState(""),
    [revision, refresh] = useState(0);
  const hosts = sessions.filter(
    (s) =>
      s.status === "online" && ["terminal", "mosh"].includes(s.sessionType),
  );
  const ids = JSON.stringify(hosts.map((s) => s.id));
  const visible = useVisible();
  useEffect(() => {
    const idsNow: string[] = JSON.parse(ids);
    set((prev) =>
      Object.fromEntries(
        Object.entries(prev).filter(([key]) => idsNow.includes(key)),
      ),
    );
    if (!visible || paused || !idsNow.length) return;
    let live = true;
    let timer: number;
    async function update() {
      await sampleGroup(
        idsNow,
        () => live,
        async (id) => {
          try {
            const value = await collect(id);
            if (live)
              set((prev) => ({
                ...prev,
                [id]: {
                  last: value,
                  history: [
                    ...(prev[id]?.history ?? []).slice(-59),
                    value.cpuPercent,
                  ],
                },
              }));
          } catch (e) {
            if (live)
              set((prev) => ({
                ...prev,
                [id]: {
                  ...prev[id],
                  history: prev[id]?.history ?? [],
                  error: errorMessage(e),
                },
              }));
          }
        },
      );
      if (live) timer = window.setTimeout(update, 5000);
    }
    void update();
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [ids, visible, paused, revision]);
  const active = hosts.find((h) => h.id === selected);
  return (
    <Modal title="监控中心" onClose={onClose} wide>
      <div className="ops">
        <div className="ops-row">
          <strong>在线会话 {hosts.length}</strong>
          <span>每轮间隔 5 秒 · CPU 最近 60 次</span>
          <label>
            提醒阈值{" "}
            <select value={threshold} onChange={(e) => limit(+e.target.value)}>
              {[70, 80, 90, 95].map((n) => (
                <option key={n} value={n}>
                  {n}%
                </option>
              ))}
            </select>
          </label>
          <button onClick={() => pause(!paused)}>
            {paused ? "继续采集" : "暂停采集"}
          </button>
          <button disabled={paused} onClick={() => refresh((v) => v + 1)}>
            立即刷新
          </button>
        </div>
        {!hosts.length && (
          <p>
            先打开 SSH 或 Mosh 会话。资源指标需要 Linux，系统服务需要 systemd。
          </p>
        )}
        {hosts.map((h) => {
          const item = data[h.id],
            m = item?.last;
          const mem = m?.memoryTotalBytes
            ? (100 * m.memoryUsedBytes) / m.memoryTotalBytes
            : 0;
          const disks =
            m?.disks
              .filter((d) => !isTemporaryDisk(d))
              .sort((a, b) => b.usedPercent - a.usedPercent) ?? [];
          const net =
            m?.networks.filter((n) => !isLoopbackNetwork(n.interfaceName)) ??
            [];
          const alerts = [
            ...(m && m.cpuPercent >= threshold ? ["CPU"] : []),
            ...(mem >= threshold ? ["内存"] : []),
            ...disks
              .filter((d) => d.usedPercent >= threshold)
              .map((d) => d.mountPoint),
          ];
          return (
            <section className="ops-host" key={h.id}>
              <div className="ops-row">
                <strong>{h.title}</strong>
                <span>
                  {m?.hostname} {m?.ip}
                </span>
                {m && (
                  <small>{new Date(m.timestamp).toLocaleTimeString()}</small>
                )}
                <button
                  aria-pressed={active === h}
                  onClick={() => select(active === h ? "" : h.id)}
                >
                  系统服务
                </button>
              </div>
              {item?.error ? (
                <p role="alert">数据过期 · {item.error}</p>
              ) : !m ? (
                <p>等待采样…</p>
              ) : (
                !paused &&
                alerts.length > 0 && (
                  <p role="alert">
                    达到 {threshold}% · {alerts.join("、")}
                  </p>
                )
              )}
              {m && (
                <>
                  <div className="ops-row">
                    <Trend history={item.history} />
                    <strong>CPU {m.cpuPercent.toFixed(1)}%</strong>
                    <span>
                      内存 {m.memoryTotalBytes ? mem.toFixed(1) + "%" : "—"}
                    </span>
                    <span>
                      交换 {formatBytes(m.swapUsedBytes)} /{" "}
                      {formatBytes(m.swapTotalBytes)}
                    </span>
                    <span>
                      磁盘{" "}
                      {disks[0]
                        ? disks[0].mountPoint + " " + disks[0].usedPercent + "%"
                        : "—"}
                    </span>
                  </div>
                  <div className="ops-row">
                    <span>
                      网络 ↓{" "}
                      {rate(net.reduce((v, n) => v + n.rxBytesPerSecond, 0))} ↑{" "}
                      {rate(net.reduce((v, n) => v + n.txBytesPerSecond, 0))}
                    </span>
                    <span>
                      磁盘读 {rate(m.diskReadBps)} · 写 {rate(m.diskWriteBps)}
                    </span>
                  </div>
                  <details>
                    <summary>各核心与挂载点</summary>
                    <p>
                      {m.cores
                        ?.map((c) => c.name + " " + Math.round(c.percent) + "%")
                        .join(" · ") || "等待第二次 CPU 采样"}
                    </p>
                    {disks.map((d) => (
                      <p key={d.filesystem + d.mountPoint}>
                        {d.mountPoint} · {d.usedPercent}% · 可用{" "}
                        {formatBytes(d.availableBytes)}
                      </p>
                    ))}
                    <p>{m.warnings.join(" · ")}</p>
                  </details>
                </>
              )}
              {active === h && (
                <ServiceManager
                  key={h.id}
                  hostname={m?.hostname || h.title}
                  sessionId={h.id}
                />
              )}
            </section>
          );
        })}
      </div>
    </Modal>
  );
}
