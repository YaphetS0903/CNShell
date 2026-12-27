import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { listen } from "@tauri-apps/api/event";
import App from "./App";
import { api } from "./lib/api";
import { useAppStore } from "./store/app-store";
import type { ConnectionProfile, TerminalSession } from "./types";
vi.mock("./features/terminal/TerminalWorkspace", () => ({
  default: () => null,
}));
vi.mock("./features/help/HelpModal", () => ({ default: () => null }));
vi.mock("./features/automation/AutomationCenter", () => ({
  default: () => null,
}));
vi.mock("./features/connections/ConnectionSidebar", () => ({
  ConnectionSidebar: () => null,
}));
vi.mock("./features/connections/ConnectionEditor", () => ({
  ConnectionEditor: () => null,
}));
vi.mock("./features/monitor/MonitorSidebar", () => ({
  MonitorSidebar: () => null,
}));
vi.mock("./features/mcp/McpApprovalCenter", () => ({
  McpApprovalCenter: () => null,
}));
vi.mock("./features/files/RemoteEditorHost", () => ({
  RemoteEditorHost: () => null,
}));
vi.mock("./lib/window-close-protection", () => ({
  registerWindowCloseProtection: () => {},
}));
vi.mock("./lib/transfer-sync", () => ({ useTransferSync: () => {} }));
vi.mock("./lib/platform", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./lib/platform")>()),
  usePlatformCapabilities: () => ({ operatingSystem: "windows" }),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));
const A = { id: "a", protocol: "ssh", name: "Host A" } as ConnectionProfile;
const B = { id: "b", protocol: "ssh", name: "Host B" } as ConnectionProfile;
const last = {
  sessions: [{ id: "old-a", connectionId: "a", cwd: "/srv/first" }],
  activeSessionId: "old-a",
};
const opened = (id: string): TerminalSession => ({
  id: "new-" + id,
  connectionId: id,
  sessionType: "terminal",
  title: id,
  status: "online",
  startedAt: "",
  lastError: null,
});
beforeEach(() => {
  vi.spyOn(api, "isDesktop").mockReturnValue(true);
  vi.spyOn(api, "onBackgroundTask").mockResolvedValue(() => {});
  vi.spyOn(api, "loadWorkspace").mockResolvedValue(last);
  vi.spyOn(api, "saveWorkspace").mockResolvedValue(undefined);
  vi.spyOn(api, "listForwards").mockResolvedValue([]);
  vi.spyOn(api, "terminalInput").mockResolvedValue(undefined);
  vi.spyOn(window, "confirm").mockReturnValue(true);
  useAppStore.setState({
    bootstrap: async () => {},
    connections: [B, A],
    sessions: [],
    activeSessionId: null,
    settingsOpen: false,
    connectionEditorOpen: false,
    loading: false,
    error: null,
    settings: { ...useAppStore.getState().settings, showWelcomeHelp: false },
  });
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});
it.each(["success", "failure"])(
  "targets only the restoring SSH session during concurrent Ctrl+T (%s)",
  async (mode) => {
    let resolve!: (session: TerminalSession) => void;
    let reject!: (error: Error) => void;
    const pending = new Promise<TerminalSession>((res, rej) => {
      resolve = res;
      reject = rej;
    });
    const open = vi
      .spyOn(api, "openTerminal")
      .mockImplementation(async (id) => (id === "a" ? pending : opened(id)));
    render(<App />);
    await waitFor(() => expect(open).toHaveBeenCalledTimes(1));
    fireEvent.keyDown(window, { ctrlKey: true, key: "t" });
    await waitFor(() =>
      expect(useAppStore.getState().activeSessionId).toEqual("new-b"),
    );
    await act(async () => {
      if (mode === "failure") reject(new Error("A failed"));
      else resolve(opened("a"));
    });
    if (mode === "failure") expect(api.terminalInput).not.toHaveBeenCalled();
    else
      expect(vi.mocked(api.terminalInput).mock.calls).toEqual([
        ["new-a", "cd -- '/srv/first'\n"],
      ]);
  },
);
it.each(["cancel", "read failure", "open failure"])(
  "protects the previous snapshot on %s",
  async (mode) => {
    vi.useFakeTimers();
    if (mode === "cancel") vi.mocked(window.confirm).mockReturnValue(false);
    if (mode === "read failure")
      vi.mocked(api.loadWorkspace).mockRejectedValue(new Error("unavailable"));
    vi.spyOn(api, "openTerminal").mockRejectedValue(new Error("offline"));
    render(<App />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4300);
    });
    expect(api.saveWorkspace).not.toHaveBeenCalled();
    if (mode === "cancel") {
      await act(async () => {
        useAppStore.getState().addSession(opened("b"));
      });
      await act(async () => {
        await vi.advanceTimersByTimeAsync(2200);
      });
      expect(api.saveWorkspace).toHaveBeenCalledWith(
        expect.objectContaining({
          sessions: [expect.objectContaining({ connectionId: "b" })],
        }),
      );
    }
  },
);
it.each(["Windows", "Mac"])(
  "can cancel leaving dirty settings through new connection on %s",
  async (mode) => {
    vi.mocked(api.loadWorkspace).mockResolvedValue(null);
    useAppStore.setState({ settingsOpen: true });
    render(<App />);
    const size = await screen.findByRole("combobox", { name: /界面缩放/ });
    fireEvent.change(size, { target: { value: "125" } });
    vi.mocked(window.confirm).mockReturnValue(false);
    if (mode === "Windows")
      fireEvent.keyDown(size, { ctrlKey: true, key: "n" });
    else {
      const menu = vi
        .mocked(listen)
        .mock.calls.find((c) => c[0] === "menu-action")![1];
      await act(async () => {
        menu({ event: "menu-action", id: 1, payload: "new_connection" });
      });
    }
    expect(window.confirm).toHaveBeenCalledWith(
      expect.stringContaining("尚未保存"),
    );
    expect(useAppStore.getState().settingsOpen).toBe(true);
    expect(useAppStore.getState().connectionEditorOpen).toBe(false);
    expect(size).toHaveValue("125");
  },
);
