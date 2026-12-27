import { render, screen } from "@testing-library/react";
import type { DownloadEvent } from "@tauri-apps/plugin-updater";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { registerEditorGuard } from "../../lib/editor-lifecycle";
import { registerSettingsGuard } from "../../lib/settings-lifecycle";
import { useAppStore } from "../../store/app-store";
import type { TransferTask } from "../../types";
import { api } from "../../lib/api";
import { UpdateSettings } from "./UpdateSettings";

const updater = vi.hoisted(() => ({ check: vi.fn() }));
vi.mock("@tauri-apps/plugin-updater", () => ({ check: updater.check }));

describe("UpdateSettings", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    updater.check.mockReset();
    useAppStore.setState({ transfers: [] });
  });

  it("does not contact an updater endpoint in browser preview", async () => {
    const user = userEvent.setup();
    render(<UpdateSettings onError={vi.fn()} />);
    await user.click(screen.getByRole("button", { name: "检查更新" }));
    expect(await screen.findByRole("status")).toHaveTextContent(
      "仅在 CNshell 桌面版",
    );
    expect(updater.check).not.toHaveBeenCalled();
  });

  it("explains the development channel and provides a manual download page", async () => {
    const user = userEvent.setup();
    const openExternal = vi
      .spyOn(api, "openExternal")
      .mockResolvedValue(undefined);
    vi.spyOn(api, "isDesktop").mockReturnValue(true);
    updater.check.mockRejectedValue(new Error("endpoints are not configured"));
    render(<UpdateSettings onError={vi.fn()} />);
    expect(screen.getByRole("status")).toHaveTextContent(
      "点击“检查更新”获取最新版本",
    );
    await user.click(screen.getByRole("button", { name: "检查更新" }));
    expect(await screen.findByRole("status")).toHaveTextContent(
      "开发构建未配置更新通道",
    );
    await user.click(screen.getByRole("button", { name: "打开手动下载页" }));
    expect(openExternal).toHaveBeenCalledWith(
      expect.stringContaining("/releases/latest"),
    );
  });

  it("offers the manual release page when the update service is unreachable", async () => {
    const user = userEvent.setup();
    const onError = vi.fn();
    updater.check.mockRejectedValue(
      new Error(
        "error sending request for url (https://raw.githubusercontent.com/example/latest.json)",
      ),
    );
    vi.spyOn(api, "isDesktop").mockReturnValue(true);

    render(<UpdateSettings onError={onError} />);
    await user.click(screen.getByRole("button", { name: "检查更新" }));

    expect(await screen.findByRole("status")).toHaveTextContent(
      "无法连接自动更新服务",
    );
    expect(onError).toHaveBeenCalledWith(
      "无法连接自动更新服务，请检查网络后重试，或打开手动下载页。",
    );
    expect(
      screen.getByRole("button", { name: "打开手动下载页" }),
    ).toBeEnabled();
  });

  it("shows signed update metadata and only installs after confirmation", async () => {
    const user = userEvent.setup();
    const close = vi.fn().mockResolvedValue(undefined);
    const install = vi.fn().mockResolvedValue(undefined);
    const download = vi
      .fn()
      .mockImplementation(async (onEvent: (event: DownloadEvent) => void) => {
        onEvent({ event: "Started", data: { contentLength: 100 } });
        onEvent({ event: "Progress", data: { chunkLength: 40 } });
        onEvent({ event: "Progress", data: { chunkLength: 60 } });
        onEvent({ event: "Finished" });
      });
    updater.check.mockResolvedValue({
      version: "0.2.0",
      currentVersion: "0.1.1",
      body: "Security fixes",
      close,
      download,
      install,
    });
    vi.spyOn(api, "isDesktop").mockReturnValue(true);
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(true);

    const saveForUpdate = vi.fn().mockResolvedValue(undefined);
    render(<UpdateSettings onError={vi.fn()} saveForUpdate={saveForUpdate} />);
    await user.click(screen.getByRole("button", { name: "检查更新" }));
    expect(await screen.findByRole("status")).toHaveTextContent(
      "发现 CNshell 0.2.0（当前 0.1.1）",
    );
    expect(screen.getByText("Security fixes")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "下载并安装 0.2.0" }));
    expect(confirm).toHaveBeenCalledWith(
      "下载并安装 CNshell 0.2.0？安装时应用可能自动退出，请先保存工作。",
    );
    expect(download).toHaveBeenCalledOnce();
    expect(install).toHaveBeenCalledOnce();
    expect(download).toHaveBeenCalledBefore(saveForUpdate);
    expect(saveForUpdate).toHaveBeenCalledBefore(install);
    expect(await screen.findByRole("status")).toHaveTextContent("更新已安装");
  });

  it.each([
    "transfer",
    "editor",
    "settings",
    "during download",
    "save failure",
  ])("prevents installation with pending work (%s)", async (mode) => {
    const user = userEvent.setup();
    const transfer = () =>
      useAppStore.setState({
        transfers: [{ id: "busy", status: "paused" } as TransferTask],
      });
    const stop = registerEditorGuard({
      canLeave: () => false,
      hasPendingWork: () => mode === "editor",
    });
    const stopSettings = registerSettingsGuard({
      dirty: mode === "settings",
      saving: false,
    });
    try {
      if (mode === "transfer") transfer();
      const download = vi.fn(async () => {
        if (mode === "during download") transfer();
      });
      const install = vi.fn();
      const save = vi.fn(async () => {
        if (mode === "save failure") throw new Error("工作区保存失败");
      });
      updater.check.mockResolvedValue({
        version: "0.2.3",
        currentVersion: "0.2.2",
        body: "",
        download,
        install,
        close: vi.fn().mockResolvedValue(undefined),
      });
      vi.spyOn(api, "isDesktop").mockReturnValue(true);
      vi.spyOn(window, "confirm").mockReturnValue(true);
      const onError = vi.fn();
      render(<UpdateSettings onError={onError} saveForUpdate={save} />);
      await user.click(screen.getByRole("button", { name: "检查更新" }));
      await user.click(
        await screen.findByRole("button", { name: "下载并安装 0.2.3" }),
      );
      expect(onError).toHaveBeenCalled();
      expect(download).toHaveBeenCalledTimes(
        mode === "during download" || mode === "save failure" ? 1 : 0,
      );
      expect(install).not.toHaveBeenCalled();
    } finally {
      stop();
      stopSettings();
      useAppStore.setState({ transfers: [] });
    }
  });
  it("keeps the current version available when installation fails", async () => {
    const user = userEvent.setup();
    const onError = vi.fn();
    updater.check.mockResolvedValue({
      version: "0.2.0",
      currentVersion: "0.1.1",
      body: null,
      close: vi.fn().mockResolvedValue(undefined),
      download: vi.fn().mockRejectedValue(new Error("bad signature")),
    });
    vi.spyOn(api, "isDesktop").mockReturnValue(true);
    vi.spyOn(window, "confirm").mockReturnValue(true);

    render(<UpdateSettings onError={onError} />);
    await user.click(screen.getByRole("button", { name: "检查更新" }));
    await user.click(
      await screen.findByRole("button", { name: "下载并安装 0.2.0" }),
    );

    expect(await screen.findByRole("status")).toHaveTextContent(
      "当前版本保持可用",
    );
    expect(onError).toHaveBeenCalledWith(
      expect.stringContaining("bad signature"),
    );
  });
});
