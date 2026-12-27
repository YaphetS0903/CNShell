import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../../lib/api";
import type { ProcessInfo } from "../../types";
import { ProcessManager } from "./ProcessManager";

const process: ProcessInfo = {
  pid: 123,
  startedAt: "Sun Jul 12 10:00:00 2026",
  user: "root",
  cpuPercent: 25,
  memoryPercent: 10,
  command: "python3 /opt/service.py --token redacted",
};
describe("ProcessManager", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    vi.spyOn(window, "confirm").mockReturnValue(true);
    vi.spyOn(api, "signalProcess").mockResolvedValue(undefined);
  });
  it("filters by full command and sends a signal with immutable identity", async () => {
    const refresh = vi.fn().mockResolvedValue(undefined);
    const user = userEvent.setup();
    render(
      <ProcessManager
        sessionId="session-1"
        processes={[process, { ...process, pid: 456, command: "nginx" }]}
        onRefresh={refresh}
        onError={vi.fn()}
      />,
    );
    await user.type(
      screen.getByRole("textbox", { name: "搜索进程" }),
      "service.py",
    );
    expect(
      screen.getByText("python3 /opt/service.py --token redacted"),
    ).toBeInTheDocument();
    expect(screen.queryByText("nginx")).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: `进程 ${process.pid} 操作` }),
    );
    await user.click(screen.getByRole("menuitem", { name: /正常终止/ }));
    await waitFor(() =>
      expect(api.signalProcess).toHaveBeenCalledWith(
        "session-1",
        process,
        "TERM",
      ),
    );
    expect(refresh).toHaveBeenCalled();
  });
});

it("searches and sorts across all pages including entries past 500", async () => {
  const user = userEvent.setup();
  const items = Array.from({ length: 520 }, (_, i) => ({
    ...process,
    pid: i + 1,
    command: "worker-" + (i + 1),
    memoryPercent: i === 519 ? 80 : 1,
  }));
  render(
    <ProcessManager
      sessionId="test"
      processes={items}
      onRefresh={vi.fn()}
      onError={vi.fn()}
    />,
  );
  expect(screen.queryByText("worker-520")).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "下一页" }));
  expect(screen.getByText("worker-101")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "内存 %" }));
  expect(screen.getByText("worker-520")).toBeInTheDocument();
  await user.type(
    screen.getByRole("textbox", { name: "搜索进程" }),
    "worker-512",
  );
  expect(screen.getByText("worker-512")).toBeInTheDocument();
  expect(screen.queryByText("worker-520")).not.toBeInTheDocument();
});
