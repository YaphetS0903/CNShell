import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, it, expect, vi } from "vitest";
import { useAppStore } from "../../store/app-store";
import { api } from "../../lib/api";
import { ServiceManager } from "./ServiceManager";
import MonitorCenter from "./MonitorCenter";
import { StorageManager } from "../settings/StorageManager";
import type { TerminalSession } from "../../types";

const host = (id: string): TerminalSession => ({
  id,
  connectionId: id,
  sessionType: "terminal",
  title: "host" + id,
  status: "online",
  startedAt: "",
  lastError: null,
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  useAppStore.setState({ sessions: [] });
});
it("requires confirmation of host and unit before acting, and disables actions offline", async () => {
  useAppStore.setState({ sessions: [host("a"), host("b")] });
  vi.spyOn(api, "serviceList").mockResolvedValue([
    {
      name: "example.service",
      active: "active",
      sub: "running",
      enabled: "enabled",
      description: "demo",
    },
  ]);
  const call = vi.spyOn(api, "serviceAction").mockResolvedValue("");
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  render(<ServiceManager sessionId="b" hostname="work-b" />);
  fireEvent.change(await screen.findByLabelText("选择系统服务"), {
    target: { value: "example.service" },
  });
  fireEvent.click(screen.getByText("重启"));
  expect(confirm).toHaveBeenCalledWith(
    expect.stringMatching(/work-b[\s\S]*example\.service/),
  );
  expect(call).not.toHaveBeenCalled();
  confirm.mockReturnValue(true);
  fireEvent.click(screen.getByText("重启"));
  await waitFor(() =>
    expect(call).toHaveBeenCalledWith("b", "example.service", "restart"),
  );
  await screen.findByText(/操作已完成/);
  act(() => useAppStore.getState().updateSession("b", { status: "failed" }));
  expect(screen.queryByText("重启")).toBeNull();
});
it("pauses monitoring while hidden and releases timers after closing", async () => {
  vi.useFakeTimers();
  const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  useAppStore.setState({
    sessions: [
      host("a"),
      { ...host("b"), status: "failed" },
      { ...host("c"), sessionType: "local" },
    ],
  });
  const call = vi
    .spyOn(api, "monitorSnapshot")
    .mockRejectedValue(new Error("offline"));
  const view = render(<MonitorCenter onClose={() => {}} />);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(10010);
  });
  expect(call).toHaveBeenCalledTimes(3);
  expect(call).toHaveBeenCalledWith("a");
  hidden.mockReturnValue(true);
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  await act(async () => {
    await vi.advanceTimersByTimeAsync(1000000);
  });
  expect(call).toHaveBeenCalledTimes(3);
  hidden.mockReturnValue(false);
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  await act(async () => {
    await vi.advanceTimersByTimeAsync(100);
  });
  expect(call).toHaveBeenCalledTimes(4);
  view.unmount();
  await vi.advanceTimersByTimeAsync(10000);
  expect(call).toHaveBeenCalledTimes(4);
});
it("applies only the previewed cleanup plan after confirmation", async () => {
  const data = {
    history: 1,
    transfers: 2,
    preview: 0,
    editor: 0,
    logs: {
      count: 2,
      bytes: 200,
      active: 1,
      files: 1,
      removable: 100,
      plan: "plan1",
      freed: 0,
      skipped: 0,
    },
  };
  const report = vi.spyOn(api, "storageReport").mockResolvedValue(data);
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  render(<StorageManager />);
  fireEvent.click(screen.getByText("存储管理"));
  const button = await screen.findByText(/清理 1 份/);
  fireEvent.click(button);
  expect(report).toHaveBeenCalledTimes(1);
  confirm.mockReturnValue(true);
  fireEvent.click(button);
  await waitFor(() => expect(report).toHaveBeenCalledWith(30, 500, "plan1"));
  await screen.findByText(/已释放/);
});
