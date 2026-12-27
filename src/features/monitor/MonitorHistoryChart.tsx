import uPlot from "uplot";
import { useEffect, useMemo, useRef } from "react";
import { useAppStore } from "../../store/app-store";
import { useSystemPrefersDark } from "../../lib/system-theme";
import type { MonitorHistorySample } from "../../lib/runtime-metrics";

type Metric = "network" | "latency";

export function MonitorHistoryChart({
  samples,
  metric,
}: {
  samples: MonitorHistorySample[];
  metric: Metric;
}) {
  const theme = useAppStore((s) => s.settings.theme);
  const prefersDark = useSystemPrefersDark();
  const host = useRef<HTMLDivElement>(null);
  const chart = useRef<uPlot | null>(null);
  const ready = samples.length >= 2;
  const data = useMemo(() => chartData(samples, metric), [metric, samples]);
  const dataRef = useRef(data);
  dataRef.current = data;

  useEffect(() => {
    const element = host.current;
    if (!element || !ready) return;
    const style = getComputedStyle(document.documentElement);
    const network = metric === "network";
    const dimensions = () => ({
      width: Math.max(network ? 120 : 2, element.clientWidth),
      height: network ? 54 : 26,
    });
    const instance = new uPlot(
      {
        ...dimensions(),
        cursor: { show: false },
        legend: { show: false },
        axes: [{ show: false }, { show: false }],
        scales: {
          x: { time: true },
          y: {
            range: (_u, min, max) => [0, Math.max(1, max ?? min ?? 1)],
          },
        },
        series: network
          ? [
              {},
              {
                label: "下载",
                stroke: style.getPropertyValue("--blue").trim(),
                width: 1.4,
              },
              {
                label: "上传",
                stroke: style.getPropertyValue("--accent").trim(),
                width: 1.4,
              },
            ]
          : [
              {},
              {
                label: "SSH 响应",
                stroke: style.getPropertyValue("--accent").trim(),
                width: 1.4,
              },
            ],
      },
      dataRef.current,
      element,
    );
    chart.current = instance;
    const resize = new ResizeObserver(() => instance.setSize(dimensions()));
    resize.observe(element);
    return () => {
      resize.disconnect();
      instance.destroy();
      if (chart.current === instance) chart.current = null;
    };
  }, [metric, ready, theme, prefersDark]);

  useEffect(() => {
    chart.current?.setData(data);
  }, [data]);

  const latest = samples.at(-1);
  const label =
    metric === "network"
      ? `网络最近五分钟趋势，当前下载 ${Math.round(latest?.received ?? 0)} 字节每秒，上传 ${Math.round(latest?.sent ?? 0)} 字节每秒`
      : `SSH 响应最近五分钟趋势，当前 ${latest?.latency == null ? "不可用" : `${Math.round(latest.latency)} 毫秒`}`;
  return (
    <div
      className="monitor-history-chart"
      ref={host}
      role="img"
      aria-label={label}
    />
  );
}

function chartData(
  samples: MonitorHistorySample[],
  metric: Metric,
): uPlot.AlignedData {
  const timestamps = samples.map((sample) => sample.timestamp / 1000);
  return metric === "network"
    ? [
        timestamps,
        samples.map((sample) => sample.received),
        samples.map((sample) => sample.sent),
      ]
    : [timestamps, samples.map((sample) => sample.latency)];
}
