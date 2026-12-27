import { render, screen } from "@testing-library/react";
import type { DownloadProgress } from "./update-client";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { registerEditorGuard } from "../../lib/editor-lifecycle";
import { registerSettingsGuard } from "../../lib/settings-lifecycle";
import { useAppStore } from "../../store/app-store";
import type { TransferTask } from "../../types";
import { api } from "../../lib/api";
import { UpdateSettings } from "./UpdateSettings";

const updater = vi.hoisted(() => ({ check: vi.fn() }));
vi.mock("./update-client", () => ({
  check: async (network: unknown) => ({
    route: "系统 HTTPS 代理",
    update: await updater.check(network),
  }),
}));

describe("UpdateSettings", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    updater.check.mockReset();
    localStorage.removeItem("cnshell.update-network.v1");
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
      .mockImplementation(
        async (onEvent: (event: DownloadProgress) => void) => {
          onEvent({
            phase: "downloading",
            received: 40,
            total: 100,
            source: "GitHub Release",
            attempt: 1,
          });
          onEvent({
            phase: "verifying",
            received: 100,
            total: 100,
            source: "GitHub Release",
            attempt: 1,
          });
        },
      );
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
  it("distinguishes download and signature failure from installation failure", async () => {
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
      expect.stringMatching(/更新下载失败.*bad signature/),
    );
  });

  it("defaults to system proxy and resets the checked candidate on a route change", async () => {
    const user = userEvent.setup();
    vi.spyOn(api, "isDesktop").mockReturnValue(true);
    const close = vi.fn().mockResolvedValue(undefined);
    updater.check
      .mockResolvedValueOnce({
        version: "0.3.1",
        currentVersion: "0.3.0",
        close,
      })
      .mockResolvedValue(null);
    const { unmount } = render(<UpdateSettings onError={vi.fn()} />);
    await user.click(screen.getByRole("button", { name: "检查更新" }));
    expect(updater.check).toHaveBeenCalledWith({ mode: "system" });
    expect(
      await screen.findByText(/本次更新网络 · 系统 HTTPS 代理/),
    ).toBeVisible();
    await user.selectOptions(screen.getByLabelText("更新代理"), "socks");
    expect(close).toHaveBeenCalledOnce();
    expect(screen.queryByText(/下载并安装/)).not.toBeInTheDocument();
    const port = screen.getByRole("spinbutton");
    const check = screen.getByRole("button", { name: "检查更新" });
    expect(check).toBeDisabled();
    await user.type(port, "65536");
    expect(check).toBeDisabled();
    await user.clear(port);
    await user.type(port, "1080");
    await user.click(check);
    expect(updater.check).toHaveBeenLastCalledWith({
      mode: "socks",
      port: 1080,
    });
    unmount();
    render(<UpdateSettings onError={vi.fn()} />);
    expect(screen.getByLabelText("更新代理")).toHaveValue("socks");
    expect(screen.getByRole("spinbutton")).toHaveValue(1080);
    await user.selectOptions(screen.getByLabelText("更新代理"), "direct");
    await user.click(screen.getByRole("button", { name: "检查更新" }));
    expect(updater.check).toHaveBeenLastCalledWith({ mode: "direct" });
  });
  it("shows resumed progress and prevents late completion after pause", async () => {
    const user = userEvent.setup();
    vi.spyOn(api, "isDesktop").mockReturnValue(true);
    vi.spyOn(window, "confirm").mockReturnValue(true);
    const close = vi.fn().mockResolvedValue(undefined);
    const install = vi.fn();
    let finish!: () => void;
    const download = (onProgress: (value: DownloadProgress) => void) => {
      onProgress({
        phase: "downloading",
        received: 60,
        total: 100,
        source: "GitHub API",
        attempt: 2,
      });
      return new Promise<void>((resolve) => {
        finish = resolve;
      });
    };
    updater.check.mockResolvedValue({
      version: "0.3.1",
      currentVersion: "0.3.0",
      close,
      install,
      download,
    });
    render(<UpdateSettings onError={vi.fn()} />);
    await user.click(screen.getByText("检查更新"));
    await user.click(await screen.findByText("下载并安装 0.3.1"));
    expect(screen.getByRole("progressbar")).toHaveValue(60);
    expect(screen.getByRole("status")).toHaveTextContent("GitHub API");
    expect(screen.getByLabelText("更新代理")).toBeDisabled();
    await user.click(screen.getByText("暂停下载"));
    finish();
    await Promise.resolve();
    expect(close).toHaveBeenCalledOnce();
    expect(install).not.toHaveBeenCalled();
    expect(screen.getByRole("status")).toHaveTextContent("已暂停");
  });
});
