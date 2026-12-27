import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api } from "../../lib/api";
import { useAppStore } from "../../store/app-store";
import type { TransferTask, TerminalSession } from "../../types";
import { TransferQueue } from "./TransferQueue";
const task: TransferTask = {
  id: "test",
  sessionId: "closed",
  connectionId: "a",
  source: "/local/test",
  destination: "/remote/test",
  direction: "upload",
  totalBytes: 10,
  transferredBytes: 1,
  conflictPolicy: "overwrite",
  status: "failed",
  error: null,
  createdAt: "",
};
const session = (connectionId: string): TerminalSession => ({
  id: "new-" + connectionId,
  connectionId,
  title: connectionId,
  sessionType: "terminal",
  status: "online",
  lastError: null,
  startedAt: "",
});
beforeEach(() => {
  vi.spyOn(api, "retryTransfer").mockResolvedValue({ ...task, id: "retry" });
  vi.spyOn(window, "confirm").mockReturnValue(true);
  useAppStore.setState({
    transfers: [task],
    activeSessionId: "new-b",
    sessions: [session("b"), session("a")],
    error: null,
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  useAppStore.setState({
    sessions: [],
    transfers: [],
    activeSessionId: null,
    error: null,
  });
});
it("requires confirmation and binds the retry to the original profile, regardless of active tab", async () => {
  render(<TransferQueue />);
  const retry = screen.getByRole("button", { name: "重试传输" });
  vi.mocked(window.confirm).mockReturnValueOnce(false);
  fireEvent.click(retry);
  expect(api.retryTransfer).not.toHaveBeenCalled();
  fireEvent.click(retry);
  expect(window.confirm).toHaveBeenCalledWith(
    expect.stringContaining("同名文件将被覆盖"),
  );
  await waitFor(() =>
    expect(api.retryTransfer).toHaveBeenCalledWith("test", "new-a"),
  );
});
it.each([undefined, "missing"])(
  "never substitutes a different server for %s",
  (connectionId) => {
    useAppStore.setState({ transfers: [{ ...task, connectionId }] });
    render(<TransferQueue />);
    fireEvent.click(screen.getByRole("button", { name: "重试传输" }));
    expect(api.retryTransfer).not.toHaveBeenCalled();
    expect(useAppStore.getState().error).toContain(
      connectionId ? "重新连接" : "重新选择文件",
    );
  },
);
