import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api } from "../../lib/api";
import { useAppStore } from "../../store/app-store";
import { MonitorSidebar } from "./MonitorSidebar";
vi.mock("./MonitorHistoryChart", () => ({ MonitorHistoryChart: () => null }));
const snapshot = {
  sessionId: "s",
  timestamp: Date.now(),
  hostname: "host",
  ip: "",
  uptimeSeconds: 0,
  load: [0, 0, 0] as [number, number, number],
  cpuPercent: 71,
  memoryUsedBytes: 0,
  memoryTotalBytes: 0,
  swapUsedBytes: 0,
  swapTotalBytes: 0,
  latencyMs: 15,
  cores: [],
  diskReadBps: null,
  diskWriteBps: null,
  collectionMs: 150,
  processes: [],
  disks: [],
  networks: [],
  warnings: [],
};
beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(api, "isDesktop").mockReturnValue(true);
  vi.spyOn(api, "monitorSnapshot").mockResolvedValue(snapshot);
  useAppStore.setState({
    sessions: [
      {
        id: "s",
        sessionType: "terminal",
        status: "online",
        connectionId: "c",
        startedAt: "",
        lastError: null,
        title: "host",
      },
    ],
    activeSessionId: "s",
    monitor: snapshot,
    settings: { ...useAppStore.getState().settings, monitorIntervalMs: 2000 },
  });
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  useAppStore.setState({
    sessions: [],
    activeSessionId: null,
    monitor: null,
    error: null,
  });
});
it("marks stale data and stops polling when offline", async () => {
  const v = render(<MonitorSidebar />);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(10);
  });
  expect(v.container.querySelector(".live-indicator")).not.toBeNull();
  expect(screen.getByText("SSH 响应").parentElement).toHaveTextContent("15 ms");
  expect(screen.getByText("采集耗时 150 ms")).toBeInTheDocument();
  act(() => useAppStore.getState().updateSession("s", { status: "failed" }));
  await act(async () => {
    await vi.advanceTimersByTimeAsync(10000);
  });
  expect(api.monitorSnapshot).toHaveBeenCalledTimes(1);
  expect(v.container.querySelector(".live-indicator")).toBeNull();
  expect(screen.getByText(/连接已断开/)).toBeVisible();
});
it("loads full processes only on demand, closes the list on disconnect", async () => {
  const list = vi.spyOn(api, "monitorProcessList").mockResolvedValue([
    {
      pid: 777,
      user: "example",
      command: "worker-test",
      startedAt: "today",
      cpuPercent: 1,
      memoryPercent: 2,
    },
  ]);
  render(<MonitorSidebar />);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(10);
  });
  expect(list).not.toHaveBeenCalled();
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: /查看全部/ }));
  });
  expect(screen.getByText("worker-test")).toBeVisible();
  act(() => useAppStore.getState().updateSession("s", { status: "closed" }));
  expect(screen.queryByText("worker-test")).not.toBeInTheDocument();
  await act(async () => {
    await vi.advanceTimersByTimeAsync(6000);
  });
  expect(list).toHaveBeenCalledTimes(1);
});
it("backs off while unavailable and immediately retries on demand", async () => {
  vi.mocked(api.monitorSnapshot).mockRejectedValue(new Error("offline"));
  const v = render(<MonitorSidebar />);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(8100);
  });
  expect(api.monitorSnapshot).toHaveBeenCalledTimes(2);
  expect(screen.getByText(/数据已过期/)).toBeVisible();
  vi.mocked(api.monitorSnapshot).mockResolvedValue(snapshot);
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "重试" }));
  });
  expect(v.container.querySelector(".live-indicator")).not.toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "暂停监控" }));
  expect(v.container.querySelector(".live-indicator")).toBeNull();
});
