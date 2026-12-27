import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api } from "../../lib/api";
import { useAppStore } from "../../store/app-store";
import { workspaceRuntime } from "../../lib/workspace-runtime";
import type { ConnectionProfile, TerminalSession } from "../../types";
import Workspace from "./TerminalWorkspace";
vi.mock("./SerialTransferPanel", () => ({ SerialTransferPanel: () => null }));
vi.mock("./TeamTerminalCenter", () => ({ TeamTerminalCenter: () => null }));
vi.mock("./TerminalView", () => ({
  TerminalView: () => <span data-testid="terminal-view" />,
}));
vi.mock("../files/FileManager", () => ({ FileManager: () => null }));
vi.mock("../monitor/SystemInfoPanel", () => ({
  SystemInfoPanel: () => <span>SSH 详情</span>,
}));
vi.mock("../../lib/platform", () => ({
  primaryShortcutPressed: () => false,
  usePlatformCapabilities: () => ({
    operatingSystem: "macos",
    shortcutModifier: "⌘",
  }),
}));
vi.mock("../../lib/system-theme", () => ({
  useSystemPrefersDark: () => false,
}));
const original: TerminalSession = {
  id: "A",
  connectionId: "profile",
  sessionType: "terminal",
  title: "Host A",
  status: "online",
  startedAt: "",
  lastError: null,
};
beforeEach(() => {
  vi.spyOn(api, "onTerminalStatus").mockResolvedValue(() => {});
  vi.spyOn(api, "sessionLogStatus").mockRejectedValue(new Error("disabled"));
  vi.spyOn(api, "closeTerminal").mockResolvedValue(undefined);
  useAppStore.setState({
    connections: [
      { id: "profile", name: "Host A", protocol: "ssh" } as ConnectionProfile,
    ],
    sessions: [original],
    activeSessionId: "A",
    activePanel: "system",
    error: null,
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  useAppStore.setState({
    sessions: [],
    activeSessionId: null,
    activePanel: "files",
  });
});
it.each(["local", "serial", "telnet"] as const)(
  "hides remote system tools on %s and restores them for SSH",
  async (sessionType) => {
    useAppStore.setState({
      sessions: [
        original,
        { ...original, id: "B", title: "Other", sessionType },
      ],
    });
    render(<Workspace connect={vi.fn()} />);
    expect(screen.getByText("SSH 详情")).toBeVisible();
    await act(async () => {
      fireEvent.click(screen.getByRole("tab", { name: /Other/ }));
    });
    expect(
      screen.queryByRole("tab", { name: "系统信息" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByText("SSH 详情")).not.toBeInTheDocument();
    await act(async () => {
      fireEvent.click(screen.getByRole("tab", { name: /Host A/ }));
    });
    expect(screen.getByText("SSH 详情")).toBeVisible();
  },
);
it.each([false, true])(
  "keeps the terminal until a replacement is ready (success=%s)",
  async (success) => {
    let finish!: (session: TerminalSession | undefined) => void;
    const pending = new Promise<TerminalSession | undefined>((resolve) => {
      finish = resolve;
    });
    render(<Workspace connect={() => pending} />);
    fireEvent.click(screen.getByRole("button", { name: "Host A 会话操作" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "重新连接" }));
    expect(api.closeTerminal).not.toHaveBeenCalled();
    const next = { ...original, id: "next" };
    await act(async () => {
      if (success) useAppStore.getState().addSession(next);
      finish(success ? next : undefined);
    });
    expect(api.closeTerminal).toHaveBeenCalledTimes(success ? 1 : 0);
    expect(useAppStore.getState().sessions.map((s) => s.id)).toEqual([
      success ? "next" : "A",
    ]);
    expect(workspaceRuntime.terminalLayout).toMatchObject({
      sessionId: success ? "next" : "A",
    });
  },
);

it.each(["failed", "online"] as const)(
  "retains RDP until the new helper reports online (%s)",
  async (status) => {
    const old = { ...original, sessionType: "rdp" as const };
    const replacement = { ...old, id: "rdp2", status: "connecting" as const };
    useAppStore.setState({ sessions: [old] });
    const close = vi.spyOn(api, "rdpClose").mockResolvedValue(undefined);
    render(
      <Workspace
        connect={async () => {
          useAppStore.getState().addSession(replacement);
          return replacement;
        }}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Host A 会话操作" }));
    await act(async () => {
      fireEvent.click(screen.getByRole("menuitem", { name: "重新连接" }));
    });
    expect(close).not.toHaveBeenCalled();
    await act(async () => {
      useAppStore.getState().updateSession(replacement.id, { status });
    });
    expect(close).toHaveBeenCalledTimes(status === "online" ? 1 : 0);
  },
);
it("waits for the serial device to be released and keeps the output on failure", async () => {
  useAppStore.setState({ sessions: [{ ...original, sessionType: "serial" }] });
  vi.spyOn(window, "confirm").mockReturnValue(true);
  const connect = vi.fn().mockResolvedValue(undefined);
  render(<Workspace connect={connect} />);
  fireEvent.click(screen.getByRole("button", { name: "Host A 会话操作" }));
  await act(async () => {
    fireEvent.click(screen.getByRole("menuitem", { name: "重新连接" }));
  });
  expect(api.closeTerminal).toHaveBeenCalledWith(original.id);
  expect(connect).not.toHaveBeenCalled();
  await act(async () => {
    useAppStore.getState().updateSession(original.id, { status: "closed" });
  });
  expect(connect).toHaveBeenCalledOnce();
  expect(useAppStore.getState().sessions[0]?.id).toBe(original.id);
});

it("cancels only an outstanding reconnect and preserves the failed tab", async () => {
  const connect = vi.fn();
  render(<Workspace connect={connect} />);
  const emit = vi.mocked(api.onTerminalStatus).mock.calls.at(-1)![0];
  act(() =>
    emit({
      sessionId: "A",
      status: "reconnecting",
      lastError: "offline",
      attempt: 3,
    }),
  );
  expect(screen.getByText(/第 3 次重连/)).toBeVisible();
  await act(async () =>
    fireEvent.click(screen.getByRole("button", { name: "取消自动重连" })),
  );
  expect(api.closeTerminal).toHaveBeenCalledWith("A", true);
  expect(useAppStore.getState().sessions).toEqual([
    expect.objectContaining({ id: "A", status: "failed" }),
  ]);
  expect(screen.getByRole("button", { name: "重新连接" })).toBeVisible();
  expect(connect).not.toHaveBeenCalled();
});

it("retains the SSH terminal instance behind a remote desktop tab", () => {
  useAppStore.setState({
    sessions: [
      original,
      { ...original, id: "rdp", sessionType: "rdp", title: "Remote" },
    ],
  });
  render(<Workspace connect={vi.fn()} />);
  const terminal = screen.getByTestId("terminal-view");
  act(() => useAppStore.getState().setActiveSession("rdp"));
  expect(screen.getByTestId("terminal-view")).toBe(terminal);
  expect(terminal.closest(".session-content")).toHaveAttribute(
    "aria-hidden",
    "true",
  );
  expect(screen.queryByText("SSH 详情")).not.toBeInTheDocument();
  act(() => useAppStore.getState().setActiveSession("A"));
  expect(screen.getByTestId("terminal-view")).toBe(terminal);
  expect(terminal.closest(".session-content")).not.toHaveAttribute(
    "aria-hidden",
  );
});
