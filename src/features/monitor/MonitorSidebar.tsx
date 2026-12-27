import { useShallow } from "zustand/react/shallow";
import {
  Activity,
  Clock3,
  Cpu,
  Gauge,
  HardDrive,
  MemoryStick,
  Network,
  Pause,
  Play,
  RefreshCw,
  ServerCog,
  Server,
  TriangleAlert,
} from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { api } from "../../lib/api";
import { useAppStore } from "../../store/app-store";
import { IconButton } from "../../components/IconButton";
import {
  errorMessage,
  formatBytes,
  isUserCancelledError,
} from "../../lib/format";
import { Modal } from "../../components/Modal";
import {
  appendMonitorHistory,
  isLoopbackNetwork,
  isTemporaryDisk,
  monitorHistoryKey,
  selectMonitorNetwork,
  shouldReportMonitorPollError,
  type MonitorHistorySample,
} from "../../lib/runtime-metrics";
import { MonitorHistoryChart } from "./MonitorHistoryChart";
import { DiskItem } from "./DiskItem";
import { ProcessList } from "./ProcessManager";
import { PanelFontSizeControl } from "../../components/PanelFontSizeControl";
import {
  panelFontSizeStorageKeys,
  usePanelFontSize,
} from "../../lib/panel-font-size";
import "./MonitorSidebar.css";

import { useVisible, collect } from "./polling";
export function MonitorSidebar({
  suspended = false,
}: { suspended?: boolean } = {}) {
  const visible = useVisible();
  const { activeSessionId, sessions, monitor, setMonitor, settings, setError } =
    useAppStore(
      useShallow((state) => ({
        activeSessionId: state.activeSessionId,
        sessions: state.sessions,
        monitor: state.monitor,
        setMonitor: state.setMonitor,
        settings: state.settings,
        setError: state.setError,
      })),
    );
  const [pausedSession, setPausedSession] = useState<string | null>(null);
  const paused = !!activeSessionId && activeSessionId === pausedSession;
  const [retry, setRetry] = useState(0);
  const [pollState, setPollState] = useState<{
    id: string;
    state: "loading" | "live" | "stale";
  } | null>(null);
  const [processSession, setProcessSession] = useState<string | null>(null);
  const [showAllDisks, setShowAllDisks] = useState(false);
  const [, setNetworkSelectionRevision] = useState(0);
  const [
    monitorFontSize,
    setMonitorFontSize,
    useAutomaticMonitorFontSize,
    monitorFontSizeAutomatic,
  ] = usePanelFontSize(panelFontSizeStorageKeys.monitor, 13);
  const histories = useRef(new Map<string, MonitorHistorySample[]>());
  const selectedNetworks = useRef(new Map<string, string>());
  const active = sessions.find((item) => item.id === activeSessionId);
  const currentMonitor = monitor?.sessionId === active?.id ? monitor : null;
  const network = currentMonitor
    ? selectMonitorNetwork(
        currentMonitor.networks,
        selectedNetworks.current.get(currentMonitor.sessionId),
      )
    : undefined;
  const history = active
    ? (histories.current.get(
        monitorHistoryKey(active.id, network?.interfaceName),
      ) ?? [])
    : [];
  const monitorStyle = {
    "--monitor-font-size": `${monitorFontSize}px`,
  } as CSSProperties;
  const sessionId = active?.id;
  const connectionId = active?.connectionId;
  const supported =
    active?.sessionType === "terminal" || active?.sessionType === "mosh";
  const online = active?.status === "online";
  const interval = settings.monitorIntervalMs;
  const stale = pollState?.id === sessionId && pollState?.state === "stale";
  const live =
    online &&
    !paused &&
    pollState?.id === sessionId &&
    pollState?.state === "live";
  const status = !online
    ? active?.status === "reconnecting"
      ? "正在重连"
      : active?.status === "connecting"
        ? "正在连接"
        : "连接已断开"
    : paused
      ? "监控已暂停"
      : stale
        ? "采集失败，数据已过期"
        : live
          ? ""
          : "正在采集 Linux 状态…";
  useEffect(() => {
    const ids = new Set(sessions.map((s) => s.id));
    for (const key of histories.current.keys())
      if (!ids.has(key.split("\u0000")[0])) histories.current.delete(key);
    for (const id of selectedNetworks.current.keys())
      if (!ids.has(id)) selectedNetworks.current.delete(id);
  }, [sessions]);
  useEffect(() => {
    setProcessSession(null);
  }, [sessionId, online, paused]);
  useEffect(() => {
    if (!sessionId || !supported) {
      setMonitor(null);
      return;
    }
    if (suspended || !visible || !online || paused || !api.isDesktop()) {
      setPollState(null);
      return;
    }
    let cancelled = false;
    let timer: number | undefined;
    let consecutiveFailures = 0;
    setPollState({ id: sessionId, state: "loading" });
    const poll = async () => {
      try {
        const snapshot = await collect(sessionId);
        if (cancelled) return;
        consecutiveFailures = 0;
        const savedName =
          selectedNetworks.current.get(sessionId) ??
          localStorage.getItem("cnshell-monitor-network-" + connectionId);
        const selected = selectMonitorNetwork(snapshot.networks, savedName);
        if (selected)
          selectedNetworks.current.set(sessionId, selected.interfaceName);
        const key = monitorHistoryKey(sessionId, selected?.interfaceName);
        // Virtual interfaces may be recreated repeatedly over a long session.
        for (const known of histories.current.keys()) {
          if (
            known.startsWith(sessionId + "\u0000") &&
            known !== key &&
            !snapshot.networks.some(
              (n) => monitorHistoryKey(sessionId, n.interfaceName) === known,
            )
          )
            histories.current.delete(known);
        }
        histories.current.set(
          key,
          appendMonitorHistory(
            histories.current.get(key) ?? [],
            {
              timestamp: snapshot.timestamp,
              cpu: snapshot.cpuPercent,
              received: selected?.rxBytesPerSecond ?? 0,
              sent: selected?.txBytesPerSecond ?? 0,
              latency: snapshot.latencyMs,
            },
            interval,
          ),
        );
        setMonitor(snapshot);
        setPollState({ id: sessionId, state: "live" });
      } catch (reason) {
        if (cancelled) return;
        consecutiveFailures++;
        setPollState({ id: sessionId, state: "stale" });
        const latest = useAppStore
          .getState()
          .sessions.find((item) => item.id === sessionId);
        if (
          !isUserCancelledError(reason) &&
          shouldReportMonitorPollError(latest, consecutiveFailures)
        )
          setError(errorMessage(reason));
      }
      if (!cancelled)
        timer = window.setTimeout(
          poll,
          Math.max(
            interval,
            Math.min(30000, interval * 2 ** Math.min(5, consecutiveFailures)),
          ),
        );
    };
    void poll();
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [
    sessionId,
    connectionId,
    online,
    supported,
    paused,
    visible,
    suspended,
    interval,
    retry,
    setError,
    setMonitor,
  ]);
  const retryButton = stale && online && !paused && (
    <button className="mini-button" onClick={() => setRetry((n) => n + 1)}>
      重试
    </button>
  );
  if (
    !active ||
    ["rdp", "local", "telnet", "serial"].includes(active.sessionType)
  )
    return (
      <aside className="monitor-sidebar monitor-empty" style={monitorStyle}>
        <ServerCog size={28} />
        <strong>服务器监控</strong>
        <span>
          {active?.sessionType === "rdp"
            ? "RDP 会话不采集 Linux 状态"
            : active?.sessionType === "local"
              ? "本地 Shell 不采集远程服务器状态"
              : active?.sessionType === "telnet"
                ? "Telnet 会话不采集远程服务器状态"
                : active?.sessionType === "serial"
                  ? "Serial 会话不采集远程服务器状态"
                  : "连接后显示实时状态"}
        </span>
      </aside>
    );
  const header = (
    <header>
      <div>{live && <span className="live-indicator" />}服务器状态</div>
      <div className="monitor-header-actions">
        <PanelFontSizeControl
          value={monitorFontSize}
          onChange={setMonitorFontSize}
          onAutomatic={useAutomaticMonitorFontSize}
          automatic={monitorFontSizeAutomatic}
          label="监控"
        />
        <IconButton
          icon={paused ? Play : Pause}
          label={paused ? "继续监控" : "暂停监控"}
          onClick={() => setPausedSession(paused ? null : active.id)}
        />
      </div>
    </header>
  );
  if (!currentMonitor)
    return (
      <aside className="monitor-sidebar" style={monitorStyle}>
        {header}
        <div className="monitor-loading">
          <RefreshCw className={online && !paused && !stale ? "spin" : ""} />
          <span>{api.isDesktop() ? status : "桌面版连接后显示实时数据"}</span>
          {retryButton}
        </div>
      </aside>
    );
  const selectableNetworks = currentMonitor.networks.filter(
    (item) => !isLoopbackNetwork(item.interfaceName),
  );
  const networkOptions = selectableNetworks.length
    ? selectableNetworks
    : currentMonitor.networks;
  const selectNetwork = (interfaceName: string) => {
    selectedNetworks.current.set(active.id, interfaceName);
    localStorage.setItem(
      `cnshell-monitor-network-${active.connectionId}`,
      interfaceName,
    );
    setNetworkSelectionRevision((revision) => revision + 1);
  };
  const primaryDisks = currentMonitor.disks.filter(
    (disk) => !isTemporaryDisk(disk),
  );
  const hiddenDiskCount = currentMonitor.disks.length - primaryDisks.length;
  const visibleDisks = showAllDisks ? currentMonitor.disks : primaryDisks;
  return (
    <aside className="monitor-sidebar" style={monitorStyle}>
      {header}
      {!live && api.isDesktop() && (
        <div className="monitor-stale" role="status">
          {status} · 上次数据 {retryButton}
        </div>
      )}
      <div className="monitor-content" tabIndex={0} aria-label="服务器监控详情">
        <section className="host-summary">
          <div className="monitor-identity">
            <Server size={20} />
            <strong title={currentMonitor.hostname || active.title}>
              {currentMonitor.hostname || active.title}
            </strong>
            <span title={currentMonitor.ip || undefined}>
              {currentMonitor.ip || "远程主机"}
            </span>
          </div>
          <small>
            <Clock3 size={13} />
            已运行 {formatUptime(currentMonitor.uptimeSeconds)}
          </small>
          <div className="load-values">
            <span>负载</span>
            <b>{currentMonitor.load[0].toFixed(2)}</b>
            <b>{currentMonitor.load[1].toFixed(2)}</b>
            <b>{currentMonitor.load[2].toFixed(2)}</b>
          </div>
        </section>
        <Metric
          icon={Cpu}
          label="CPU"
          value={currentMonitor.cpuPercent}
          caption={`${currentMonitor.cpuPercent.toFixed(1)}%`}
        />
        <Sparkline values={history.map((sample) => sample.cpu)} />
        <Metric
          icon={MemoryStick}
          label="内存"
          value={percent(
            currentMonitor.memoryUsedBytes,
            currentMonitor.memoryTotalBytes,
          )}
          caption={`${formatBytes(currentMonitor.memoryUsedBytes)} / ${formatBytes(currentMonitor.memoryTotalBytes)}`}
        />
        <Metric
          icon={Gauge}
          label="交换"
          value={percent(
            currentMonitor.swapUsedBytes,
            currentMonitor.swapTotalBytes,
          )}
          caption={`${formatBytes(currentMonitor.swapUsedBytes)} / ${formatBytes(currentMonitor.swapTotalBytes)}`}
        />
        <section className="monitor-section process-section">
          <button disabled={!live} onClick={() => setProcessSession(active.id)}>
            <Activity size={14} />
            进程排行<span>查看全部</span>
          </button>
          <div className="process-list">
            <div className="process-list-header">
              <span>进程</span>
              <code>内存</code>
              <code>CPU</code>
            </div>
            {currentMonitor.processes.slice(0, 5).map((process) => (
              <div key={process.pid}>
                <span title={process.command}>{process.command}</span>
                <code>{process.memoryPercent.toFixed(1)}%</code>
                <code>{process.cpuPercent.toFixed(1)}%</code>
              </div>
            ))}
          </div>
        </section>
        <section className="monitor-section">
          <div className="monitor-network-heading">
            <h3>
              <Network size={14} />
              网络
            </h3>
            {networkOptions.length > 1 ? (
              <select
                aria-label="监控网卡"
                value={network?.interfaceName ?? ""}
                onChange={(event) => selectNetwork(event.target.value)}
              >
                {networkOptions.map((item) => (
                  <option key={item.interfaceName} value={item.interfaceName}>
                    {item.interfaceName}
                  </option>
                ))}
              </select>
            ) : (
              <code>{network?.interfaceName ?? "无网卡"}</code>
            )}
          </div>
          <div className="network-values">
            <span>↓ {formatBytes(network?.rxBytesPerSecond ?? 0)}/s</span>
            <span>↑ {formatBytes(network?.txBytesPerSecond ?? 0)}/s</span>
          </div>
          <MonitorHistoryChart samples={history} metric="network" />
          <div className="monitor-latency">
            <span title="SSH 通道打开请求的往返耗时，包含服务器响应时间">
              SSH 响应
            </span>
            <MonitorHistoryChart samples={history} metric="latency" />
            <strong>{currentMonitor.latencyMs?.toFixed(0) ?? "—"} ms</strong>
          </div>
          <small>
            采集耗时 {currentMonitor.collectionMs?.toFixed(0) ?? "—"} ms
          </small>
        </section>
        <section className="monitor-section disk-section">
          <div className="monitor-disk-heading">
            <h3>
              <HardDrive size={14} />
              磁盘
            </h3>
            {hiddenDiskCount > 0 && (
              <button
                type="button"
                onClick={() => setShowAllDisks((value) => !value)}
              >
                {showAllDisks
                  ? "隐藏临时挂载"
                  : `全部挂载点 +${hiddenDiskCount}`}
              </button>
            )}
          </div>
          {visibleDisks.map((disk) => (
            <DiskItem
              key={`${disk.filesystem}-${disk.mountPoint}`}
              disk={disk}
            />
          ))}
        </section>
        {currentMonitor.warnings.map((warning) => (
          <div className="monitor-warning" key={warning}>
            <TriangleAlert size={13} />
            {warning}
          </div>
        ))}
      </div>
      <footer>
        {paused ? "已暂停 · " : ""}更新于{" "}
        {new Date(currentMonitor.timestamp).toLocaleTimeString()}
      </footer>
      {processSession === active.id && online && !paused && (
        <Modal
          title={`${currentMonitor.hostname} · 进程`}
          onClose={() => setProcessSession(null)}
          wide
        >
          <ProcessList
            key={active.id}
            sessionId={active.id}
            onError={setError}
            interval={interval}
          />
        </Modal>
      )}
    </aside>
  );
}

function Metric({
  icon: Icon,
  label,
  value,
  caption,
}: {
  icon: typeof Cpu;
  label: string;
  value: number;
  caption: string;
}) {
  const normalized = Math.min(100, Math.max(0, value));
  return (
    <div className="metric">
      <div>
        <span>
          <Icon size={13} />
          {label}
        </span>
        <strong>{caption}</strong>
      </div>
      <div
        className="metric-bar"
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(normalized)}
        aria-valuetext={caption}
      >
        <i style={{ width: `${normalized}%` }} />
      </div>
    </div>
  );
}
function Sparkline({ values }: { values: number[] }) {
  const points =
    values.length > 1
      ? values
          .map(
            (value, index) =>
              `${(index / (values.length - 1)) * 100},${28 - (value / 100) * 24}`,
          )
          .join(" ")
      : "0,28 100,28";
  const latest = values.at(-1) ?? 0;
  return (
    <svg
      className="sparkline"
      viewBox="0 0 100 30"
      preserveAspectRatio="none"
      role="img"
      aria-label={`CPU 最近趋势，当前 ${latest.toFixed(1)}%`}
    >
      <polygon
        fill="var(--accent)"
        opacity="0.12"
        points={`0,30 ${points} 100,30`}
      />
      <polyline points={points} />
    </svg>
  );
}
const percent = (used: number, total: number) =>
  total ? (used / total) * 100 : 0;
const formatUptime = (seconds: number) => {
  const days = Math.floor(seconds / 86400);
  const hours = Math.floor((seconds % 86400) / 3600);
  return `${days} 天 ${hours} 小时`;
};
