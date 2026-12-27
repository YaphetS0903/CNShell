import { useShallow } from "zustand/react/shallow";
import {
  Activity,
  ClipboardList,
  Clock3,
  ChevronDown,
  ChevronUp,
  Columns2,
  Terminal,
  Copy,
  FileClock,
  Files,
  Highlighter,
  History,
  MoreHorizontal,
  Maximize2,
  Minimize2,
  PanelBottom,
  PanelBottomOpen,
  RadioTower,
  RefreshCw,
  Rows2,
  Search,
  ServerCog,
  Sparkles,
  Users,
  X,
} from "lucide-react";
import {
  createRef,
  useCallback,
  useEffect,
  useRef,
  useState,
  useMemo,
} from "react";
import { ToolPopover } from "../../components/ToolPopover";
import { defaultSettings } from "../../types";
import { api } from "../../lib/api";
import { useAppStore } from "../../store/app-store";
import { IconButton } from "../../components/IconButton";
import { TerminalView, type TerminalActions } from "./TerminalView";
import { FileManager } from "../files/FileManager";
import { TransferQueue } from "../files/TransferQueue";
import { SystemInfoPanel } from "../monitor/SystemInfoPanel";
import type {
  ConnectionProfile,
  SessionLogStatus,
  TerminalSession,
} from "../../types";

const isInteractiveTerminal = (
  session: TerminalSession | undefined,
): session is TerminalSession =>
  Boolean(session && session.sessionType !== "rdp");
import { clampPanelSize, resizeFromKeyboard } from "../../lib/layout";
import { RdpWorkspace } from "../rdp/RdpWorkspace";
import "./TerminalWorkspace.css";
import {
  DEFAULT_BOTTOM_HEIGHT,
  workspaceRuntime,
} from "../../lib/workspace-runtime";
import { CommandPanel } from "./CommandPanel";
import { SessionLogDialog } from "./SessionLogDialog";
import { TriggerRulesDialog } from "./TriggerRulesDialog";
import { BatchExecutionDialog } from "./BatchExecutionDialog";
import { TerminalSplitLayout } from "./TerminalSplitLayout";
import {
  layoutRects,
  layoutSessions,
  mapLayoutSessions,
  leaf,
  removeLeaf,
  splitLeaf,
  updateRatio,
  validateLayout,
  type SplitDirection,
  type TerminalLayout,
} from "./terminal-layout";
import { GlobalTerminalSearch } from "./GlobalTerminalSearch";
import { PasteHistoryDialog, PasteSafetyDialog } from "./PasteSafetyDialog";
import { pasteRisk } from "./terminal-safety";
import { errorMessage } from "../../lib/format";
import {
  resolveTerminalPreferences,
  resolveTerminalTheme,
  withTerminalFontSize,
} from "./terminal-preferences";
import { SerialTransferPanel } from "./SerialTransferPanel";
import { TeamTerminalCenter } from "./TeamTerminalCenter";
import { AiAssistantDialog } from "./AiAssistantDialog";
import {
  primaryShortcutPressed,
  usePlatformCapabilities,
} from "../../lib/platform";
import { useSystemPrefersDark } from "../../lib/system-theme";

// RDP reports "connecting" before the helper is ready. Serial ports must
// be released by the reader before the same device can be opened again.
function waitForSession(
  id: string,
  until: "online" | "closed",
  timeoutMs: number,
): Promise<boolean> {
  return new Promise((resolve) => {
    const done = (ok: boolean) => {
      window.clearTimeout(timer);
      unsubscribe();
      resolve(ok);
    };
    const check = () => {
      const session = useAppStore
        .getState()
        .sessions.find((item) => item.id === id);
      if (!session) done(false);
      else if (session.status === until) done(true);
      else if (session.status === "failed" || session.status === "closed")
        done(false);
    };
    const timer = window.setTimeout(() => done(false), timeoutMs);
    const unsubscribe = useAppStore.subscribe(check);
    check();
  });
}

export default function TerminalWorkspace({
  connect,
}: {
  connect: (profile: ConnectionProfile) => Promise<TerminalSession | undefined>;
}) {
  const platform = usePlatformCapabilities();
  const bottomPanelShortcut = `${platform.shortcutModifier}${platform.shortcutModifier === "⌘" ? "" : "+"}J`;
  const systemPrefersDark = useSystemPrefersDark();
  const {
    sessions,
    connections,
    activeSessionId,
    activePanel: selectedPanel,
    setActiveSession,
    updateSession,
    removeSession,
    setPanel,
    settings,
    saveSettings,
    setError,
  } = useAppStore(
    useShallow((state) => ({
      sessions: state.sessions,
      connections: state.connections,
      activeSessionId: state.activeSessionId,
      activePanel: state.activePanel,
      setActiveSession: state.setActiveSession,
      updateSession: state.updateSession,
      removeSession: state.removeSession,
      setPanel: state.setPanel,
      settings: state.settings,
      saveSettings: state.saveSettings,
      setError: state.setError,
    })),
  );
  const orderedTabs = useMemo(
    () => [...sessions].sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned)),
    [sessions],
  );
  const [findOpen, setFindOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [findResult, setFindResult] = useState({
    resultIndex: -1,
    resultCount: 0,
  });
  const [bottomOpen, setBottomOpen] = useState(true);
  const [bottomHeight, setBottomHeight] = useState(() =>
    clampPanelSize(
      Number(localStorage.getItem("cnshell-bottom-height")) ||
        DEFAULT_BOTTOM_HEIGHT,
      210,
      520,
    ),
  );
  const [bottomMaximized, setBottomMaximized] = useState(false);
  const previousBottomHeight = useRef(bottomHeight);
  const stackRef = useRef<HTMLDivElement>(null);
  const [logDialogOpen, setLogDialogOpen] = useState(false);
  const [logActiveBySession, setLogActiveBySession] = useState<
    Record<string, boolean>
  >({});
  const [triggerDialogOpen, setTriggerDialogOpen] = useState(false);
  const [aiAssistantOpen, setAiAssistantOpen] = useState(false);
  const [batchDialogOpen, setBatchDialogOpen] = useState(false);
  const [globalSearchOpen, setGlobalSearchOpen] = useState(false);
  const [pasteHistoryOpen, setPasteHistoryOpen] = useState(false);
  const [teamTerminalOpen, setTeamTerminalOpen] = useState(false);
  const [pasteRequest, setPasteRequest] = useState<{
    sessionId: string;
    text: string;
  } | null>(null);
  const [copyMode, setCopyMode] = useState(false);
  const [showTimestamps, setShowTimestamps] = useState(false);
  const [activityVersion, setActivityVersion] = useState(0);
  const [terminalLayout, setTerminalLayout] = useState<TerminalLayout | null>(
    null,
  );
  const [tabMenu, setTabMenu] = useState<string | null>(null);
  const updateLogStatus = useCallback((status: SessionLogStatus) => {
    setLogActiveBySession((current) => ({
      ...current,
      [status.sessionId]: status.active,
    }));
  }, []);
  const toggleBottomPanel = useCallback(
    () => setBottomOpen((open) => !open),
    [],
  );
  const [refs] = useState(
    () => new Map<string, React.RefObject<TerminalActions | null>>(),
  );
  sessions.forEach((session) => {
    if (isInteractiveTerminal(session) && !refs.has(session.id))
      refs.set(session.id, createRef<TerminalActions>());
  });
  const runFind = (term: string, direction: "next" | "previous" = "next") => {
    const actions = activeSessionId ? refs.get(activeSessionId)?.current : null;
    if (!actions || !term.trim()) {
      setFindResult({ resultIndex: -1, resultCount: 0 });
      return;
    }
    if (direction === "previous") actions.findPrevious(term);
    else actions.findNext(term);
    const update = () => setFindResult(actions.searchResult());
    update();
    window.requestAnimationFrame(update);
  };
  const closeFind = () => {
    if (activeSessionId) refs.get(activeSessionId)?.current?.clearSearch();
    setFindOpen(false);
    setQuery("");
    setFindResult({ resultIndex: -1, resultCount: 0 });
  };
  const toggleBottomMaximize = () => {
    if (bottomMaximized) {
      setBottomHeight(previousBottomHeight.current);
      setBottomMaximized(false);
      return;
    }
    previousBottomHeight.current = bottomHeight;
    setBottomHeight(
      clampPanelSize((stackRef.current?.clientHeight ?? 700) - 180, 210, 520),
    );
    setBottomMaximized(true);
  };
  useEffect(() => {
    if (!tabMenu) return;
    const pointerDown = (event: PointerEvent) => {
      const target = event.target as Element | null;
      if (!target?.closest(`[data-session-id="${CSS.escape(tabMenu)}"]`))
        setTabMenu(null);
    };
    const keyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setTabMenu(null);
    };
    document.addEventListener("pointerdown", pointerDown);
    document.addEventListener("keydown", keyDown);
    return () => {
      document.removeEventListener("pointerdown", pointerDown);
      document.removeEventListener("keydown", keyDown);
    };
  }, [tabMenu]);
  useEffect(() => {
    const session =
      sessions.find((item) => item.id === activeSessionId) ?? sessions[0];
    if (!isInteractiveTerminal(session)) return;
    let cancelled = false;
    void api
      .sessionLogStatus(session.id)
      .then((status) => {
        if (!cancelled) updateLogStatus(status);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [activeSessionId, sessions, updateLogStatus]);
  useEffect(() => {
    if (
      logDialogOpen ||
      triggerDialogOpen ||
      aiAssistantOpen ||
      batchDialogOpen ||
      globalSearchOpen ||
      pasteHistoryOpen ||
      teamTerminalOpen
    )
      setTabMenu(null);
  }, [
    aiAssistantOpen,
    batchDialogOpen,
    globalSearchOpen,
    logDialogOpen,
    pasteHistoryOpen,
    teamTerminalOpen,
    triggerDialogOpen,
  ]);
  const [recent, setRecent] = useState<{ id: string; title: string }[]>([]);
  const reopen = useCallback(async () => {
    const last = recent[0];
    if (!last) return;
    const profile = connections.find((c) => c.id === last.id);
    if (!profile) {
      setError("原连接已被删除");
      setRecent((list) => list.slice(1));
      return;
    }
    if (await connect(profile))
      setRecent((list) => list.filter((i) => i !== last));
  }, [connect, connections, recent, setError]);
  const close = useCallback(
    async (id: string, alreadyClosed = false, replaced = false) => {
      if (!useAppStore.getState().prepareCloseSession(id)) return false;
      const session = useAppStore
        .getState()
        .sessions.find((item) => item.id === id);
      setTerminalLayout((current) =>
        current ? removeLeaf(current, id) : null,
      );
      if (!alreadyClosed)
        try {
          if (session?.sessionType === "rdp") await api.rdpClose(id);
          else await api.closeTerminal(id);
        } catch {
          /* already disconnected */
        }
      if (session && !alreadyClosed && !replaced)
        setRecent((list) =>
          [{ id: session.connectionId, title: session.title }, ...list].slice(
            0,
            10,
          ),
        );
      setLogActiveBySession((current) => {
        const next = { ...current };
        delete next[id];
        return next;
      });
      workspaceRuntime.triggerEventsBySession.delete(id);
      workspaceRuntime.terminalSelectionBySession.delete(id);
      workspaceRuntime.terminalTimestampsBySession.delete(id);
      workspaceRuntime.terminalSearchBySession.delete(id);
      removeSession(id);
      refs.delete(id);
      workspaceRuntime.remoteFileBrowserBySession.delete(id);
      workspaceRuntime.cwdBySession.delete(id);
      workspaceRuntime.terminalActivity.delete(id);
      return true;
    },
    [refs, removeSession],
  );
  const profileFor = (session: TerminalSession) =>
    connections.find((item) => item.id === session.connectionId);
  const duplicate = async (session: TerminalSession) => {
    const profile = profileFor(session);
    if (profile) await connect(profile);
  };
  const reconnecting = useRef(new Set<string>());
  const reconnect = async (session: TerminalSession) => {
    const profile = profileFor(session);
    if (!profile || reconnecting.current.has(session.id)) return;
    reconnecting.current.add(session.id);
    try {
      const serial = session.sessionType === "serial";
      if (
        serial &&
        session.status !== "closed" &&
        session.status !== "failed"
      ) {
        if (!confirm("重连串口需要先释放设备，会中断当前串口传输。继续吗？"))
          return;
        await api.closeTerminal(session.id);
        if (!(await waitForSession(session.id, "closed", 5000))) {
          setError("串口尚未释放，请稍后重试");
          return;
        }
      }
      const replacement = await connect(profile);
      if (
        !replacement ||
        replacement.id === session.id ||
        replacement.connectionId !== session.connectionId
      )
        return;
      if (!(await waitForSession(replacement.id, "online", 60000))) return;
      const store = useAppStore.getState();
      if (!store.sessions.some((item) => item.id === session.id)) return;
      if (!store.prepareCloseSession(session.id)) return;
      setTerminalLayout((current) => {
        if (!current) return current;
        const ids = layoutSessions(current);
        if (!ids.includes(session.id)) return current;
        return mapLayoutSessions(
          current,
          new Map(
            ids.map((id) => [id, id === session.id ? replacement.id : id]),
          ),
        );
      });
      if (session.pinned) updateSession(replacement.id, { pinned: true });
      await close(session.id, serial, true);
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      reconnecting.current.delete(session.id);
    }
  };
  const selectSession = useCallback(
    (id: string) => {
      const session = useAppStore
        .getState()
        .sessions.find((item) => item.id === id);
      if (isInteractiveTerminal(session)) {
        setTerminalLayout((current) =>
          current && layoutSessions(current).includes(id) ? current : leaf(id),
        );
        workspaceRuntime.terminalActivity.delete(id);
        setActivityVersion((value) => value + 1);
      }
      if (
        session?.sessionType === "rdp" &&
        (session.status === "online" || session.status === "reconnecting")
      )
        void api.rdpFocus(id).catch((reason) => setError(errorMessage(reason)));
      setActiveSession(id);
    },
    [setActiveSession, setError],
  );
  const split = async (session: TerminalSession, direction: SplitDirection) => {
    if (session.sessionType === "rdp") return;
    const profile = profileFor(session);
    if (!profile) return;
    const created = await connect(profile);
    if (created) {
      setTerminalLayout((current) =>
        splitLeaf(
          current ?? leaf(session.id),
          session.id,
          created.id,
          direction,
        ),
      );
      setActiveSession(session.id);
    }
  };
  const removeFromLayout = (id: string) => {
    setTerminalLayout((current) => (current ? removeLeaf(current, id) : null));
    const remaining = terminalLayout
      ? layoutSessions(terminalLayout).filter((item) => item !== id)
      : [];
    if (remaining[0]) setActiveSession(remaining[0]);
  };
  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing) return;
      const target = event.target;
      const primary = primaryShortcutPressed(event, platform.operatingSystem);
      const dialog = document.querySelector(
        '[role="dialog"][aria-modal="true"]',
      );
      if (dialog) {
        // Only the independent editor supports navigating the workspace behind it.
        if (
          primary &&
          !event.altKey &&
          !event.shiftKey &&
          target instanceof Element &&
          target.closest(".text-editor") &&
          target.closest('[role="dialog"]') === dialog &&
          !target.closest("input,textarea,select")
        ) {
          if (event.key.toLowerCase() === "j") {
            event.preventDefault();
            toggleBottomPanel();
          } else if (/^[1-9]$/.test(event.key)) {
            const session = orderedTabs[Number(event.key) - 1];
            if (session && session.sessionType !== "rdp") {
              event.preventDefault();
              selectSession(session.id);
            }
          }
        }
        return;
      }
      if (
        target instanceof Element &&
        !target.closest(".terminal-host,.terminal-find") &&
        target.closest('input,textarea,select,[contenteditable="true"]')
      )
        return;
      if (primary && event.shiftKey && event.key.toLowerCase() === "t") {
        event.preventDefault();
        void reopen();
        return;
      }
      if (
        primary &&
        !event.shiftKey &&
        event.key.toLowerCase() === "f" &&
        sessions.find((item) => item.id === activeSessionId)?.sessionType ===
          "terminal"
      ) {
        event.preventDefault();
        setFindOpen(true);
      }
      if (primary && event.shiftKey && event.key.toLowerCase() === "f") {
        event.preventDefault();
        setGlobalSearchOpen(true);
      }
      if (
        primary &&
        event.shiftKey &&
        event.key.toLowerCase() === "c" &&
        activeSessionId
      ) {
        event.preventDefault();
        setCopyMode(true);
        refs.get(activeSessionId)?.current?.copyMode("start");
      }
      if (copyMode && activeSessionId) {
        if (event.key === "ArrowUp" || event.key === "ArrowDown") {
          event.preventDefault();
          refs
            .get(activeSessionId)
            ?.current?.copyMode(event.key === "ArrowUp" ? "up" : "down");
        }
        if (event.key === "Enter") {
          event.preventDefault();
          refs.get(activeSessionId)?.current?.copyMode("copy");
        }
        if (event.key === "Escape") {
          event.preventDefault();
          refs.get(activeSessionId)?.current?.copyMode("exit");
          setCopyMode(false);
        }
      }
      if (primary && event.key.toLowerCase() === "j") {
        event.preventDefault();
        toggleBottomPanel();
      }
      if (primary && event.key.toLowerCase() === "k" && activeSessionId) {
        event.preventDefault();
        refs.get(activeSessionId)?.current?.clear();
      }
      if (
        primary &&
        activeSessionId &&
        ["=", "+", "-", "0"].includes(event.key)
      ) {
        const session = sessions.find((item) => item.id === activeSessionId);
        if (isInteractiveTerminal(session)) {
          event.preventDefault();
          const current = resolveTerminalPreferences(
            settings,
            session.connectionId,
          ).fontSize;
          const next =
            event.key === "0"
              ? defaultSettings.terminal.fontSize
              : current + (event.key === "-" ? -1 : 1);
          void saveSettings(
            withTerminalFontSize(settings, session.connectionId, next),
          ).catch((reason) => setError(errorMessage(reason)));
        }
      }
      if (primary && event.key.toLowerCase() === "w" && activeSessionId) {
        const session = sessions.find((item) => item.id === activeSessionId);
        if (
          session &&
          (!settings.confirmCloseActiveSession ||
            confirm(`关闭“${session.title}”会话？`))
        ) {
          event.preventDefault();
          void close(session.id);
        }
      }
      if (primary && /^[1-9]$/.test(event.key)) {
        const session = orderedTabs[Number(event.key) - 1];
        if (session) {
          event.preventDefault();
          selectSession(session.id);
        }
      }
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [
    activeSessionId,
    close,
    copyMode,
    platform.operatingSystem,
    refs,
    selectSession,
    reopen,
    orderedTabs,
    sessions,
    settings.confirmCloseActiveSession,
    settings,
    saveSettings,
    setError,
    toggleBottomPanel,
  ]);
  useEffect(() => {
    window.addEventListener("cnshell-toggle-files", toggleBottomPanel);
    return () =>
      window.removeEventListener("cnshell-toggle-files", toggleBottomPanel);
  }, [toggleBottomPanel]);
  useEffect(() => {
    const applyPreset = (event: Event) => {
      const detail = (
        event as CustomEvent<{
          bottomOpen: boolean;
          bottomHeight?: number;
          panel?: "files" | "commands" | "transfers" | "system";
        }>
      ).detail;
      setBottomOpen(detail.bottomOpen);
      setBottomMaximized(false);
      if (detail.bottomHeight)
        setBottomHeight(clampPanelSize(detail.bottomHeight, 210, 520));
      if (detail.panel) setPanel(detail.panel);
    };
    window.addEventListener("cnshell-apply-workspace-preset", applyPreset);
    return () =>
      window.removeEventListener("cnshell-apply-workspace-preset", applyPreset);
  }, [setPanel]);
  useEffect(() => {
    const paste = (event: Event) => {
      const detail = (event as CustomEvent<{ sessionId: string; text: string }>)
        .detail;
      if (!detail.text) return;
      workspaceRuntime.pasteHistory = [
        detail.text,
        ...workspaceRuntime.pasteHistory.filter((item) => item !== detail.text),
      ].slice(0, 20);
      const risk = pasteRisk(detail.text);
      if (risk.multiline || risk.highRisk) setPasteRequest(detail);
      else refs.get(detail.sessionId)?.current?.paste(detail.text);
    };
    const activity = () => setActivityVersion((value) => value + 1);
    window.addEventListener("cnshell-paste-request", paste);
    window.addEventListener("cnshell-terminal-activity", activity);
    return () => {
      window.removeEventListener("cnshell-paste-request", paste);
      window.removeEventListener("cnshell-terminal-activity", activity);
    };
  }, [refs]);
  useEffect(() => {
    const handler = () => {
      const session = useAppStore
        .getState()
        .sessions.find(
          (item) => item.id === useAppStore.getState().activeSessionId,
        );
      if (
        session &&
        (!useAppStore.getState().settings.confirmCloseActiveSession ||
          confirm(`关闭“${session.title}”会话？`))
      )
        void close(session.id);
    };
    window.addEventListener("cnshell-close-session", handler);
    return () => window.removeEventListener("cnshell-close-session", handler);
  }, [close]);
  useEffect(() => {
    localStorage.setItem("cnshell-bottom-height", String(bottomHeight));
  }, [bottomHeight]);
  useEffect(() => {
    workspaceRuntime.terminalLayout = terminalLayout;
    workspaceRuntime.bottomOpen = bottomOpen;
    workspaceRuntime.bottomHeight = bottomHeight;
  }, [terminalLayout, bottomOpen, bottomHeight]);
  useEffect(() => {
    const restore = (event: Event) => {
      const detail = (
        event as CustomEvent<{
          terminalLayout?: unknown;
          splitSessionId?: string | null;
          bottomOpen: boolean;
          bottomHeight: number;
        }>
      ).detail;
      const available = new Set(
        useAppStore
          .getState()
          .sessions.filter((item) => isInteractiveTerminal(item))
          .map((item) => item.id),
      );
      const restored =
        validateLayout(detail.terminalLayout, available) ??
        (detail.splitSessionId && available.has(detail.splitSessionId)
          ? leaf(detail.splitSessionId)
          : null);
      setTerminalLayout(restored);
      setBottomOpen(detail.bottomOpen);
      setBottomHeight(clampPanelSize(detail.bottomHeight, 210, 520));
    };
    window.addEventListener("cnshell-restore-layout", restore);
    return () => window.removeEventListener("cnshell-restore-layout", restore);
  }, []);
  useEffect(() => {
    const listener = api.onTerminalStatus((status) =>
      updateSession(status.sessionId, {
        status: status.status,
        lastError: status.lastError,
        reconnectAt: status.attempt
          ? Date.now() + 1000 * ([1, 2, 5, 10, 30][status.attempt - 1] ?? 0)
          : undefined,
        reconnectAttempt: status.attempt ?? undefined,
      }),
    );
    return () => {
      void listener.then((unlisten) => unlisten());
    };
  }, [updateSession]);
  useEffect(() => {
    const active = useAppStore
      .getState()
      .sessions.find(
        (item) => item.id === useAppStore.getState().activeSessionId,
      );
    if (isInteractiveTerminal(active))
      setTerminalLayout((current) => current ?? leaf(active.id));
  }, [activeSessionId]);
  useEffect(() => {
    if (!activeSessionId) return;
    document
      .getElementById("session-tab-" + activeSessionId)
      ?.scrollIntoView?.({ inline: "nearest", block: "nearest" });
  }, [activeSessionId]);
  if (!sessions.length)
    return (
      <>
        <main className="welcome-workspace">
          <div className="welcome-mark">
            <Terminal size={38} strokeWidth={1.7} />
          </div>
          <span className="eyebrow">欢迎使用 CNshell</span>
          <h2>从左侧选择一台服务器</h2>
          <p>点击连接打开会话，文件、传输与监控将随会话切换。</p>
          <button
            className="button secondary welcome-team-terminal"
            onClick={() => setTeamTerminalOpen(true)}
          >
            <RadioTower size={14} />
            在线团队终端
          </button>
          {recent[0] && (
            <button className="button secondary" onClick={() => void reopen()}>
              重新打开 {recent[0].title}
            </button>
          )}
          <div className="shortcut-row">
            <kbd>{platform.shortcutModifier}N</kbd>
            <span>新建连接</span>
            <kbd>{platform.shortcutModifier}T</kbd>
            <span>打开终端</span>
            <kbd>{platform.shortcutModifier}?</kbd>
            <span>查看帮助</span>
          </div>
        </main>
        <TeamTerminalCenter
          open={teamTerminalOpen}
          onClose={() => setTeamTerminalOpen(false)}
          sessions={sessions}
          activeSessionId={activeSessionId}
          onError={setError}
        />
      </>
    );
  const active =
    sessions.find((item) => item.id === activeSessionId) ?? sessions[0];
  const supportsSystem =
    active.sessionType === "terminal" || active.sessionType === "mosh";
  const activePanel =
    selectedPanel === "system" && !supportsSystem ? "files" : selectedPanel;
  const effectiveLayout = isInteractiveTerminal(active)
    ? terminalLayout && layoutSessions(terminalLayout).includes(active.id)
      ? terminalLayout
      : leaf(active.id)
    : null;
  const rects = effectiveLayout ? layoutRects(effectiveLayout) : [];
  const rectBySession = new Map(rects.map((rect) => [rect.sessionId, rect]));
  const visibleIds = new Set(rectBySession.keys());
  const terminalThemeFor = (session: TerminalSession) =>
    isInteractiveTerminal(session)
      ? resolveTerminalTheme(
          settings,
          resolveTerminalPreferences(settings, session.connectionId),
          systemPrefersDark,
        )
      : undefined;
  const activeTerminalTheme = terminalThemeFor(active);
  return (
    <main className="workspace">
      <div className="workspace-bar">
        <div
          className="session-tabs"
          role="tablist"
          aria-label="打开的会话"
          onKeyDown={(event) =>
            moveTabFocus(
              event,
              orderedTabs.map((session) => session.id),
              active.id,
              selectSession,
              "session-tab-",
            )
          }
        >
          {orderedTabs.map((session) => {
            const tag = profileFor(session)?.tags?.find((t) =>
              /^(生产|测试|开发|预发|prod(uction)?|dev|test|staging)$/i.test(t),
            );
            const sessionTerminalTheme = terminalThemeFor(session);
            return (
              <div
                className="session-tab-wrap"
                data-session-id={session.id}
                key={session.id}
              >
                <button
                  id={`session-tab-${session.id}`}
                  role="tab"
                  aria-selected={session.id === active.id}
                  aria-controls={`session-panel-${session.id}`}
                  tabIndex={session.id === active.id ? 0 : -1}
                  aria-label={`${session.title}，${sessionStatusLabel(session.status)}${session.lastError ? `，${session.lastError}` : ""}`}
                  className={`session-tab ${session.id === active.id ? "active" : ""} ${visibleIds.has(session.id) ? "in-layout" : ""}`}
                  style={
                    session.id === active.id && sessionTerminalTheme
                      ? ({
                          "--terminal-tab-background":
                            sessionTerminalTheme.background,
                          "--terminal-tab-foreground":
                            sessionTerminalTheme.foreground,
                        } as React.CSSProperties)
                      : undefined
                  }
                  onClick={() => {
                    setTabMenu(null);
                    selectSession(session.id);
                  }}
                >
                  <span
                    className={`status-dot ${session.status}`}
                    aria-hidden="true"
                  />
                  {session.pinned && <small aria-label="已固定">◆</small>}
                  {tag && (
                    <small
                      className={
                        /^(生产|prod)/i.test(tag) ? "ops-production" : "ops-tag"
                      }
                    >
                      {tag}
                    </small>
                  )}
                  <span className="session-name" title={session.title}>
                    {session.title}
                  </span>
                  {workspaceRuntime.terminalActivity.has(session.id) && (
                    <i className="activity-mark" aria-label="有后台活动" />
                  )}
                  {session.status !== "online" && (
                    <small>{sessionStatusLabel(session.status)}</small>
                  )}
                </button>
                <IconButton
                  icon={MoreHorizontal}
                  label={`${session.title} 会话操作`}
                  className="tab-menu-trigger"
                  aria-haspopup="menu"
                  aria-expanded={tabMenu === session.id}
                  onClick={() =>
                    setTabMenu(tabMenu === session.id ? null : session.id)
                  }
                />
                {tabMenu === session.id && (
                  <div
                    className="tab-context-menu"
                    role="menu"
                    ref={(menu) => {
                      const trigger = menu?.previousElementSibling;
                      if (!menu || !trigger) return;
                      const rect = trigger.getBoundingClientRect();
                      const scale =
                        menu.getBoundingClientRect().width / menu.offsetWidth ||
                        1;
                      menu.style.left =
                        Math.max(
                          5,
                          Math.min(
                            rect.left / scale - 90,
                            (window.innerWidth - 6) / scale - menu.offsetWidth,
                          ),
                        ) + "px";
                      menu.style.top = rect.bottom / scale + 3 + "px";
                    }}
                  >
                    <button
                      role="menuitem"
                      onClick={() => {
                        setTabMenu(null);
                        updateSession(session.id, { pinned: !session.pinned });
                      }}
                    >
                      {session.pinned ? "取消固定" : "固定标签"}
                    </button>
                    {recent[0] && (
                      <button
                        role="menuitem"
                        title={recent[0].title}
                        onClick={() => {
                          setTabMenu(null);
                          void reopen();
                        }}
                      >
                        重开已关闭标签 ⇧{platform.shortcutModifier}T
                      </button>
                    )}
                    <button
                      role="menuitem"
                      onClick={() => {
                        setTabMenu(null);
                        void duplicate(session);
                      }}
                    >
                      <Copy size={13} />
                      复制会话
                    </button>
                    <button
                      role="menuitem"
                      onClick={() => {
                        setTabMenu(null);
                        void reconnect(session);
                      }}
                    >
                      <RefreshCw size={13} />
                      重新连接
                    </button>
                    {isInteractiveTerminal(session) && (
                      <>
                        <button
                          role="menuitem"
                          onClick={() => {
                            setTabMenu(null);
                            void split(session, "vertical");
                          }}
                        >
                          <Columns2 size={13} />
                          左右拆分
                        </button>
                        <button
                          role="menuitem"
                          onClick={() => {
                            setTabMenu(null);
                            void split(session, "horizontal");
                          }}
                        >
                          <Rows2 size={13} />
                          上下拆分
                        </button>
                        {visibleIds.size > 1 && visibleIds.has(session.id) && (
                          <button
                            role="menuitem"
                            onClick={() => {
                              setTabMenu(null);
                              removeFromLayout(session.id);
                            }}
                          >
                            <X size={13} />
                            移出拆分布局
                          </button>
                        )}
                      </>
                    )}
                    <button
                      role="menuitem"
                      className="danger"
                      onClick={() => {
                        if (
                          !settings.confirmCloseActiveSession ||
                          confirm(`关闭“${session.title}”会话？`)
                        )
                          void close(session.id);
                        setTabMenu(null);
                      }}
                    >
                      <X size={13} />
                      关闭
                    </button>
                  </div>
                )}
              </div>
            );
          })}
        </div>
        <div className="session-tools" role="group" aria-label="终端工具">
          {isInteractiveTerminal(active) && (
            <IconButton
              icon={PanelBottom}
              label={`${bottomOpen ? "隐藏" : "显示"}底部工具面板（${bottomPanelShortcut}）`}
              active={bottomOpen}
              onClick={toggleBottomPanel}
            />
          )}
          <IconButton
            icon={RadioTower}
            label="在线团队终端"
            active={teamTerminalOpen}
            onClick={() => setTeamTerminalOpen(true)}
          />
          <IconButton
            icon={Users}
            label="多主机执行"
            onClick={() => setBatchDialogOpen(true)}
          />
          {isInteractiveTerminal(active) && (
            <>
              <IconButton
                icon={ClipboardList}
                label="粘贴历史"
                onClick={() => setPasteHistoryOpen(true)}
              />
              <IconButton
                icon={Clock3}
                label="行时间戳"
                active={showTimestamps}
                onClick={() => setShowTimestamps(!showTimestamps)}
              />
              <IconButton
                icon={Sparkles}
                label="AI 辅助"
                onClick={() => setAiAssistantOpen(true)}
              />
              <IconButton
                icon={Search}
                label="搜索终端"
                onClick={() => setFindOpen(!findOpen)}
                active={findOpen}
              />
              <ToolPopover
                key={active.id}
                icon={MoreHorizontal}
                label="更多终端工具"
                closeOnAction
                active={logActiveBySession[active.id]}
              >
                <button onClick={() => setGlobalSearchOpen(true)}>
                  <Search size={15} />
                  跨标签搜索
                </button>
                <button onClick={() => setTriggerDialogOpen(true)}>
                  <Highlighter size={15} />
                  高亮与通知
                </button>
                <button onClick={() => setLogDialogOpen(true)}>
                  <FileClock size={15} />
                  会话日志（
                  {logActiveBySession[active.id] ? "正在记录" : "未记录"}）
                </button>
              </ToolPopover>
            </>
          )}
        </div>
      </div>
      <div
        id={`session-panel-${active.id}`}
        role="tabpanel"
        aria-labelledby={`session-tab-${active.id}`}
        className="session-panel"
      >
        {active.sessionType === "rdp" && (
          <RdpWorkspace
            session={active}
            onFocus={() =>
              void api
                .rdpFocus(active.id)
                .catch((reason) => setError(errorMessage(reason)))
            }
            onHide={() =>
              void api
                .rdpHide(active.id)
                .catch((reason) => setError(errorMessage(reason)))
            }
            onReconnect={() => void reconnect(active)}
            onClose={() => void close(active.id)}
          />
        )}
        {/* Keep the terminal buffers and subscriptions alive while FreeRDP is in front. */}
        <div
          className="session-content"
          aria-hidden={active.sessionType === "rdp" || undefined}
        >
          {active.sessionType === "terminal" &&
            (active.status === "reconnecting" ||
              active.status === "failed") && (
              <Recovery
                key={active.id}
                session={active}
                retry={() => void reconnect(active)}
                cancel={() =>
                  void api
                    .closeTerminal(active.id, true)
                    .then(() =>
                      updateSession(active.id, {
                        status: "failed",
                        lastError: "已取消自动重连",
                      }),
                    )
                    .catch((e) => setError(errorMessage(e)))
                }
              />
            )}
          {findOpen && active.sessionType !== "rdp" && (
            <form
              className="terminal-find"
              onSubmit={(event) => {
                event.preventDefault();
                runFind(query, "next");
              }}
            >
              <Search size={14} />
              <input
                autoFocus
                value={query}
                onChange={(event) => {
                  setQuery(event.target.value);
                  runFind(event.target.value, "next");
                }}
                placeholder="在终端中查找"
                aria-label="搜索终端输出"
              />
              <span
                className="terminal-find-result"
                role="status"
                aria-live="polite"
              >
                {query
                  ? findResult.resultCount
                    ? `${findResult.resultIndex + 1}/${findResult.resultCount}`
                    : "无匹配"
                  : ""}
              </span>
              <IconButton
                icon={ChevronUp}
                label="上一个匹配"
                disabled={!query || !findResult.resultCount}
                onClick={() => runFind(query, "previous")}
              />
              <IconButton
                icon={ChevronDown}
                label="下一个匹配"
                disabled={!query || !findResult.resultCount}
                onClick={() => runFind(query, "next")}
              />
              <IconButton icon={X} label="关闭搜索" onClick={closeFind} />
            </form>
          )}
          <div
            className={`terminal-stack ${bottomOpen ? "with-bottom" : ""}`}
            ref={stackRef}
            style={
              bottomOpen
                ? ({
                    "--bottom-panel-height": `${bottomHeight}px`,
                  } as React.CSSProperties)
                : undefined
            }
          >
            <div
              className="terminal-area"
              style={
                activeTerminalTheme
                  ? ({
                      "--terminal-area-background":
                        activeTerminalTheme.background,
                      "--terminal-area-foreground":
                        activeTerminalTheme.foreground,
                    } as React.CSSProperties)
                  : undefined
              }
            >
              {sessions
                .filter((session) => isInteractiveTerminal(session))
                .map((session) => {
                  const rect = rectBySession.get(session.id);
                  const style = rect
                    ? ({
                        left: `${rect.left}%`,
                        top: `${rect.top}%`,
                        width: `${rect.width}%`,
                        height: `${rect.height}%`,
                      } as React.CSSProperties)
                    : undefined;
                  return (
                    <TerminalView
                      key={session.id}
                      ref={refs.get(session.id)}
                      session={session}
                      visible={Boolean(rect)}
                      focused={session.id === active.id}
                      showTimestamps={showTimestamps}
                      bottomPanelOpen={bottomOpen}
                      bottomPanelShortcut={bottomPanelShortcut}
                      onToggleBottomPanel={toggleBottomPanel}
                      style={style}
                    />
                  );
                })}
              {effectiveLayout && (
                <TerminalSplitLayout
                  layout={effectiveLayout}
                  onRatioChange={(id, ratio) =>
                    setTerminalLayout((current) =>
                      current ? updateRatio(current, id, ratio) : current,
                    )
                  }
                />
              )}
              {!bottomOpen && (
                <button
                  type="button"
                  className="bottom-panel-reopen"
                  aria-label={`显示底部工具面板（${bottomPanelShortcut}）`}
                  onClick={() => setBottomOpen(true)}
                >
                  <PanelBottomOpen size={15} aria-hidden="true" />
                  <span>工具面板</span>
                  <kbd>{bottomPanelShortcut}</kbd>
                </button>
              )}
            </div>
            {copyMode && (
              <div className="copy-mode-badge">
                Copy Mode · ↑↓ 选择行 · Return 复制 · Esc 退出
              </div>
            )}
            {bottomOpen && active.sessionType !== "rdp" && (
              <div
                className="panel-resizer horizontal"
                role="separator"
                aria-label="调整底部工具区高度"
                aria-orientation="horizontal"
                aria-valuemin={210}
                aria-valuemax={520}
                aria-valuenow={bottomHeight}
                tabIndex={0}
                onPointerDown={(event) => {
                  event.currentTarget.setPointerCapture(event.pointerId);
                  const startY = event.clientY;
                  const initial = bottomHeight;
                  const maximum = Math.min(
                    520,
                    (stackRef.current?.clientHeight ?? 730) - 180,
                  );
                  const move = (moveEvent: PointerEvent) =>
                    setBottomHeight(
                      clampPanelSize(
                        initial + startY - moveEvent.clientY,
                        210,
                        maximum,
                      ),
                    );
                  const stop = () => {
                    window.removeEventListener("pointermove", move);
                    window.removeEventListener("pointerup", stop);
                  };
                  window.addEventListener("pointermove", move);
                  window.addEventListener("pointerup", stop);
                }}
                onKeyDown={(event) => {
                  const next = resizeFromKeyboard(
                    bottomHeight,
                    event.key,
                    "horizontal",
                  );
                  if (next === bottomHeight) return;
                  event.preventDefault();
                  setBottomHeight(
                    clampPanelSize(
                      next,
                      210,
                      Math.min(
                        520,
                        (stackRef.current?.clientHeight ?? 730) - 180,
                      ),
                    ),
                  );
                }}
              />
            )}
            {bottomOpen && active.sessionType !== "rdp" && (
              <section className="bottom-panel">
                <nav
                  className="panel-tabs"
                  aria-label="会话工具"
                  role="tablist"
                  onKeyDown={(event) =>
                    moveTabFocus(
                      event,
                      supportsSystem
                        ? panelOrder
                        : panelOrder.filter((id) => id !== "system"),
                      activePanel,
                      setPanel,
                      "tool-tab-",
                    )
                  }
                >
                  <button
                    id="tool-tab-files"
                    role="tab"
                    aria-selected={activePanel === "files"}
                    aria-controls="tool-panel"
                    tabIndex={activePanel === "files" ? 0 : -1}
                    className={activePanel === "files" ? "active" : ""}
                    onClick={() => setPanel("files")}
                  >
                    <Files size={15} />
                    文件
                  </button>
                  <button
                    id="tool-tab-commands"
                    role="tab"
                    aria-selected={activePanel === "commands"}
                    aria-controls="tool-panel"
                    tabIndex={activePanel === "commands" ? 0 : -1}
                    className={activePanel === "commands" ? "active" : ""}
                    onClick={() => setPanel("commands")}
                  >
                    <History size={15} />
                    快捷命令
                  </button>
                  <button
                    id="tool-tab-transfers"
                    role="tab"
                    aria-selected={activePanel === "transfers"}
                    aria-controls="tool-panel"
                    tabIndex={activePanel === "transfers" ? 0 : -1}
                    className={activePanel === "transfers" ? "active" : ""}
                    onClick={() => setPanel("transfers")}
                  >
                    <Activity size={15} />
                    传输
                  </button>
                  {supportsSystem && (
                    <button
                      id="tool-tab-system"
                      role="tab"
                      aria-selected={activePanel === "system"}
                      aria-controls="tool-panel"
                      tabIndex={activePanel === "system" ? 0 : -1}
                      className={activePanel === "system" ? "active" : ""}
                      onClick={() => setPanel("system")}
                    >
                      <ServerCog size={15} />
                      系统信息
                    </button>
                  )}
                  <IconButton
                    icon={bottomMaximized ? Minimize2 : Maximize2}
                    label={
                      bottomMaximized ? "恢复工具面板高度" : "放大工具面板"
                    }
                    className="panel-maximize"
                    onClick={toggleBottomMaximize}
                  />
                  <IconButton
                    icon={X}
                    label="折叠工具面板"
                    className="panel-close"
                    onClick={() => setBottomOpen(false)}
                  />
                </nav>
                <div
                  id="tool-panel"
                  role="tabpanel"
                  aria-labelledby={`tool-tab-${activePanel}`}
                  className="panel-content"
                >
                  {activePanel === "files" &&
                    (active.sessionType === "serial" ? (
                      <SerialTransferPanel
                        key={active.id}
                        session={active}
                        onError={setError}
                      />
                    ) : ["local", "telnet"].includes(active.sessionType) ? (
                      <div className="empty-files">
                        <Files size={28} />
                        <span>
                          {active.sessionType === "telnet"
                            ? "Telnet 会话不提供远程文件面板"
                            : "本地 Shell 使用终端命令访问本机文件"}
                        </span>
                      </div>
                    ) : (
                      <FileManager key={active.id} session={active} />
                    ))}{" "}
                  {activePanel === "commands" && (
                    <CommandPanel session={active} onError={setError} />
                  )}{" "}
                  {activePanel === "transfers" && <TransferQueue />}{" "}
                  {activePanel === "system" && (
                    <SystemInfoPanel sessionId={active.id} />
                  )}
                </div>
              </section>
            )}
          </div>
        </div>
      </div>
      {logDialogOpen && isInteractiveTerminal(active) && (
        <SessionLogDialog
          session={active}
          onClose={() => setLogDialogOpen(false)}
          onError={(message) => setError(message)}
          onStatusChange={updateLogStatus}
        />
      )}
      {triggerDialogOpen && isInteractiveTerminal(active) && (
        <TriggerRulesDialog
          session={active}
          onClose={() => setTriggerDialogOpen(false)}
          onError={(message) => setError(message)}
        />
      )}
      {aiAssistantOpen && isInteractiveTerminal(active) && (
        <AiAssistantDialog
          session={active}
          onClose={() => setAiAssistantOpen(false)}
          onError={(message) => setError(message)}
        />
      )}
      {batchDialogOpen && (
        <BatchExecutionDialog
          connections={connections}
          connect={connect}
          onClose={() => setBatchDialogOpen(false)}
          onError={(message) => setError(message)}
        />
      )}
      {pasteRequest && (
        <PasteSafetyDialog
          text={pasteRequest.text}
          onClose={() => setPasteRequest(null)}
          onConfirm={() => {
            refs.get(pasteRequest.sessionId)?.current?.paste(pasteRequest.text);
            setPasteRequest(null);
          }}
        />
      )}
      {pasteHistoryOpen && (
        <PasteHistoryDialog
          items={workspaceRuntime.pasteHistory}
          onClose={() => setPasteHistoryOpen(false)}
          onClear={() => {
            workspaceRuntime.pasteHistory = [];
            setActivityVersion(activityVersion + 1);
          }}
          onSelect={(text) => {
            setPasteHistoryOpen(false);
            const request = { sessionId: active.id, text };
            const risk = pasteRisk(text);
            if (risk.multiline || risk.highRisk) setPasteRequest(request);
            else refs.get(active.id)?.current?.paste(text);
          }}
        />
      )}
      {globalSearchOpen && (
        <GlobalTerminalSearch
          sessions={sessions.filter((item) => isInteractiveTerminal(item))}
          onClose={() => setGlobalSearchOpen(false)}
          onSelect={(sessionId, line) => {
            selectSession(sessionId);
            requestAnimationFrame(() =>
              refs.get(sessionId)?.current?.selectLine(line),
            );
            setGlobalSearchOpen(false);
          }}
        />
      )}
      <TeamTerminalCenter
        open={teamTerminalOpen}
        onClose={() => setTeamTerminalOpen(false)}
        sessions={sessions}
        activeSessionId={activeSessionId}
        onError={setError}
      />
    </main>
  );
}

const sessionStatusLabel = (status: TerminalSession["status"]) =>
  ({
    connecting: "连接中",
    online: "在线",
    reconnecting: "重连中",
    failed: "失败",
    closed: "已关闭",
  })[status];
const panelOrder = ["files", "commands", "transfers", "system"] as const;

function moveTabFocus<T extends string>(
  event: React.KeyboardEvent,
  ids: readonly T[],
  active: T,
  select: (id: T) => void,
  idPrefix: string,
) {
  if ((event.target as HTMLElement).getAttribute("role") !== "tab") return;
  if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
  event.preventDefault();
  const current = Math.max(0, ids.indexOf(active));
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? ids.length - 1
        : event.key === "ArrowRight"
          ? (current + 1) % ids.length
          : (current - 1 + ids.length) % ids.length;
  const id = ids[next];
  if (!id) return;
  select(id);
  requestAnimationFrame(() =>
    document.getElementById(`${idPrefix}${id}`)?.focus(),
  );
}

function Recovery({
  session,
  retry,
  cancel,
}: {
  session: TerminalSession;
  retry: () => void;
  cancel: () => void;
}) {
  const [now, setNow] = useState(Date.now);
  const waiting = session.status === "reconnecting";
  useEffect(() => {
    if (!waiting) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [waiting]);
  const left = Math.ceil(((session.reconnectAt ?? 0) - now) / 1000);
  return (
    <div className="ops-row recovery" title={session.lastError ?? ""}>
      <span>
        {waiting
          ? "第 " +
            (session.reconnectAttempt ?? 1) +
            " 次重连 · " +
            (left > 0 ? left + " 秒后重试" : "连接中…")
          : session.lastError || "连接已断开"}
      </span>
      <button className="mini-button" onClick={waiting ? cancel : retry}>
        {waiting ? "取消自动重连" : "重新连接"}
      </button>
    </div>
  );
}
