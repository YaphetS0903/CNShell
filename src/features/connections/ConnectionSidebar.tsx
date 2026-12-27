import { useShallow } from "zustand/react/shallow";
import {
  ChevronRight,
  CircleOff,
  ListFilter,
  Copy,
  Download,
  Edit3,
  Folder,
  FolderInput,
  Monitor,
  MoreHorizontal,
  Network,
  Plus,
  RotateCcw,
  Search,
  Server,
  Share,
  ShieldCheck,
  Star,
  Stethoscope,
  TerminalSquare,
  Trash2,
  Usb,
} from "lucide-react";
import { save } from "@tauri-apps/plugin-dialog";
import { useCallback, useMemo, useState, useEffect } from "react";
import { api } from "../../lib/api";
import { useAppStore } from "../../store/app-store";
import type { ConnectionProfile, Folder as FolderModel } from "../../types";
import { IconButton } from "../../components/IconButton";
import { useConnectionImport } from "./useConnectionImport";
import { errorMessage } from "../../lib/format";
import { TunnelManager } from "./TunnelManager";
import { ConnectionDiagnostics } from "./ConnectionDiagnostics";
import { ConnectionFolderTree } from "./ConnectionFolderTree";
import { usePlatformCapabilities } from "../../lib/platform";
import { nextConnectionCopyName } from "./connection-names";
import "./ConnectionSidebar.css";

export function ConnectionSidebar({
  connect,
}: {
  connect: (profile: ConnectionProfile) => Promise<void>;
}) {
  const platform = usePlatformCapabilities();
  const { connections, openConnectionEditor, refreshConnections, setError } =
    useAppStore(
      useShallow((state) => ({
        connections: state.connections,
        openConnectionEditor: state.openConnectionEditor,
        refreshConnections: state.refreshConnections,
        setError: state.setError,
      })),
    );
  const activeConnectionId = useAppStore(
    (state) =>
      state.sessions.find((item) => item.id === state.activeSessionId)
        ?.connectionId,
  );
  const [query, setQuery] = useState("");
  const [menuId, setMenuId] = useState<string | null>(null);
  const [tunnelConnection, setTunnelConnection] =
    useState<ConnectionProfile | null>(null);
  const [diagnosticConnection, setDiagnosticConnection] =
    useState<ConnectionProfile | null>(null);
  const importer = useConnectionImport(refreshConnections, setError, true);
  const [folders, setFolders] = useState<FolderModel[]>([]);
  const [collapsedFolders, setCollapsedFolders] = useState(
    () => new Set(readStoredIds("cnshell-collapsed-folders")),
  );
  useEffect(() => {
    localStorage.setItem(
      "cnshell-collapsed-folders",
      JSON.stringify([...collapsedFolders]),
    );
  }, [collapsedFolders]);
  const [deleted, setDeleted] = useState<ConnectionProfile[]>([]);
  const [connectionOrder, setConnectionOrder] = useState<string[]>(() =>
    readStoredIds("cnshell-connection-order"),
  );
  const [favoriteIds, setFavoriteIds] = useState<Set<string>>(
    () => new Set(readStoredIds("cnshell-favorite-connections")),
  );
  const [folderFilter, setFolderFilter] = useState<
    string | "all" | "favorites" | "recent" | "ungrouped" | "trash"
  >("all");
  const [protocolFilter, setProtocolFilter] = useState<
    "all" | "ssh" | "rdp" | "local" | "telnet" | "serial"
  >("all");
  const loadFolders = useCallback(
    () =>
      api
        .listFolders()
        .then(setFolders)
        .catch((error) => setError(errorMessage(error))),
    [setError],
  );
  useEffect(() => {
    void loadFolders();
  }, [loadFolders, connections]);
  const loadDeleted = useCallback(
    () =>
      api
        .listDeletedConnections()
        .then(setDeleted)
        .catch((error) => setError(errorMessage(error))),
    [setError],
  );
  useEffect(() => {
    if (folderFilter === "trash") void loadDeleted();
  }, [folderFilter, loadDeleted, connections]);
  const order = useMemo(
    () => new Map(connectionOrder.map((id, i) => [id, i])),
    [connectionOrder],
  );
  const filtered = useMemo(
    () =>
      (folderFilter === "trash" ? deleted : connections)
        .filter((item) =>
          `${item.name} ${item.host} ${item.tags.join(" ")}`
            .toLowerCase()
            .includes(query.trim().toLowerCase()),
        )
        .filter(
          (item) =>
            protocolFilter === "all" || item.protocol === protocolFilter,
        )
        .filter(
          (item) =>
            folderFilter === "trash" ||
            folderFilter === "all" ||
            (folderFilter === "favorites" && favoriteIds.has(item.id)) ||
            (folderFilter === "recent" && Boolean(item.lastConnectedAt)) ||
            (folderFilter === "ungrouped" && !item.folderId) ||
            item.folderId === folderFilter,
        )
        .sort((a, b) => {
          if (
            folderFilter !== "trash" &&
            favoriteIds.has(a.id) !== favoriteIds.has(b.id)
          )
            return favoriteIds.has(a.id) ? -1 : 1;
          if (folderFilter === "recent")
            return (b.lastConnectedAt ?? "").localeCompare(
              a.lastConnectedAt ?? "",
            );
          const aIndex = order.get(a.id) ?? -1,
            bIndex = order.get(b.id) ?? -1;
          if (aIndex >= 0 || bIndex >= 0)
            return (
              (aIndex < 0 ? Number.MAX_SAFE_INTEGER : aIndex) -
              (bIndex < 0 ? Number.MAX_SAFE_INTEGER : bIndex)
            );
          return a.name.localeCompare(b.name, "zh-CN");
        }),
    [
      connections,
      deleted,
      query,
      folderFilter,
      protocolFilter,
      order,
      favoriteIds,
    ],
  );
  useEffect(() => {
    localStorage.setItem(
      "cnshell-connection-order",
      JSON.stringify(connectionOrder),
    );
  }, [connectionOrder]);
  useEffect(() => {
    localStorage.setItem(
      "cnshell-favorite-connections",
      JSON.stringify([...favoriteIds]),
    );
  }, [favoriteIds]);
  useEffect(() => {
    if (!menuId) return;
    const clickAway = (event: PointerEvent) => {
      if (!(event.target as Element)?.closest(".connection-row.is-menu-open"))
        setMenuId(null);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMenuId(null);
    };
    document.addEventListener("pointerdown", clickAway);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", clickAway);
      document.removeEventListener("keydown", escape);
    };
  }, [menuId]);
  const renameFolder = async (folder: FolderModel) => {
    const name = prompt("重命名文件夹", folder.name);
    if (!name) return;
    try {
      await api.saveFolder(folder.id, name, folder.parentId);
      await loadFolders();
    } catch (error) {
      setError(errorMessage(error));
    }
  };
  const deleteFolder = async (folder: FolderModel) => {
    if (
      !confirm(
        `删除文件夹“${folder.name}”及其全部子文件夹？其中连接会移到未分组。`,
      )
    )
      return;
    try {
      await api.deleteFolder(folder.id);
      setFolderFilter("all");
      await Promise.all([loadFolders(), refreshConnections()]);
    } catch (error) {
      setError(errorMessage(error));
    }
  };
  const dropConnection = async (
    event: React.DragEvent,
    folderId: string | null,
  ) => {
    event.preventDefault();
    const id = event.dataTransfer.getData("text/cnshell-connection");
    if (!id) return;
    try {
      await api.moveConnection(id, folderId);
      await refreshConnections();
    } catch (error) {
      setError(errorMessage(error));
    }
  };
  const reorderConnection = (event: React.DragEvent, targetId: string) => {
    event.preventDefault();
    event.stopPropagation();
    const sourceId = event.dataTransfer.getData("text/cnshell-connection");
    if (!sourceId || sourceId === targetId) return;
    setConnectionOrder((previous) => {
      const ids = new Set(connections.map((item) => item.id));
      const order = [...previous.filter((id) => ids.delete(id)), ...ids].filter(
        (id) => id !== sourceId,
      );
      const targetIndex = order.indexOf(targetId);
      order.splice(targetIndex < 0 ? order.length : targetIndex, 0, sourceId);
      return order;
    });
  };
  const remove = async (connection: ConnectionProfile) => {
    if (!confirm(`将“${connection.name}”移到已删除项目？已打开会话不会断开。`))
      return;
    try {
      await api.deleteConnection(connection.id);
      setMenuId(null);
      await Promise.all([refreshConnections(), loadDeleted()]);
    } catch (error) {
      setError(errorMessage(error));
    }
  };
  const restore = async (connection: ConnectionProfile) => {
    try {
      await api.restoreConnection(connection.id);
      setMenuId(null);
      await Promise.all([refreshConnections(), loadDeleted()]);
    } catch (error) {
      setError(errorMessage(error));
    }
  };
  const purge = async (connection: ConnectionProfile) => {
    if (
      !confirm(
        `永久删除“${connection.name}”及其${platform.credentialStoreName}凭据？此操作无法撤销。`,
      )
    )
      return;
    try {
      await api.purgeConnection(connection.id);
      setMenuId(null);
      await loadDeleted();
    } catch (error) {
      setError(errorMessage(error));
    }
  };
  const duplicate = async (connection: ConnectionProfile) => {
    try {
      const name = nextConnectionCopyName(
        connection.name,
        connections.map((item) => item.name),
      );
      await api.duplicateConnection(connection.id, crypto.randomUUID(), name);
      setMenuId(null);
      await refreshConnections();
    } catch (error) {
      setError(errorMessage(error));
    }
  };
  const folderPath = (folder: FolderModel) => {
    const names = [folder.name];
    let parent = folder.parentId;
    const seen = new Set([folder.id]);
    while (parent) {
      const match = folders.find((item) => item.id === parent);
      if (!match || seen.has(match.id)) break;
      seen.add(match.id);
      names.unshift(match.name);
      parent = match.parentId;
    }
    return names.join(" / ");
  };
  const move = async (connection: ConnectionProfile) => {
    const choices = [
      "0：未分组",
      ...folders.map((folder, index) => `${index + 1}：${folderPath(folder)}`),
    ];
    const answer = prompt(
      `移动到文件夹：\n${choices.join("\n")}`,
      String(
        Math.max(
          0,
          folders.findIndex((folder) => folder.id === connection.folderId) + 1,
        ),
      ),
    );
    if (answer == null) return;
    const index = Number(answer);
    if (!Number.isInteger(index) || index < 0 || index > folders.length) {
      setError("请输入列表中的文件夹编号");
      return;
    }
    try {
      await api.moveConnection(
        connection.id,
        index === 0 ? null : folders[index - 1].id,
      );
      setMenuId(null);
      await refreshConnections();
    } catch (error) {
      setError(errorMessage(error));
    }
  };
  const exportOne = async (connection: ConnectionProfile) => {
    try {
      const path = await save({
        defaultPath: `${connection.name}.cnshell.json`,
      });
      if (!path) return;
      await api.exportConnection(connection.id, path);
      setMenuId(null);
    } catch (error) {
      setError(errorMessage(error));
    }
  };
  const needsLocalKey = (item: ConnectionProfile) =>
    item.protocol === "ssh" &&
    ((item.authType === "privateKey" && !item.privateKeyPath) ||
      (item.authType === "sshCertificate" &&
        (!item.privateKeyPath || !item.certificatePath)));
  const openConnection = (item: ConnectionProfile) =>
    needsLocalKey(item) ? openConnectionEditor(item) : connect(item);
  const toggleFolder = (id: string) =>
    setCollapsedFolders((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const toggleFavorite = (id: string) =>
    setFavoriteIds((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const grouped =
    folderFilter === "all" && !query.trim() && protocolFilter === "all";
  const { groups, expanded, counts } = useMemo(() => {
    const groups = new Map<string | null, ConnectionProfile[]>();
    const ids = new Set(folders.map((item) => item.id));
    for (const entry of filtered) {
      const key =
        entry.folderId && ids.has(entry.folderId) ? entry.folderId : null;
      const entries = groups.get(key);
      if (entries) entries.push(entry);
      else groups.set(key, [entry]);
    }
    return {
      groups,
      expanded: new Set([...ids].filter((id) => !collapsedFolders.has(id))),
      counts: new Map(
        folders.map(({ id }) => [id, groups.get(id)?.length ?? 0]),
      ),
    };
  }, [folders, filtered, collapsedFolders]);
  const renderConnection = (connection: ConnectionProfile) => (
    <div
      className={`connection-row${menuId === connection.id ? " is-menu-open" : ""}`}
      aria-current={
        activeConnectionId === connection.id && folderFilter !== "trash"
          ? "true"
          : undefined
      }
      key={connection.id}
      role="listitem"
      draggable={folderFilter !== "trash"}
      onDragStart={(event) => {
        event.dataTransfer.setData("text/cnshell-connection", connection.id);
        event.dataTransfer.effectAllowed = "move";
      }}
      onDragOver={(event) => {
        if (folderFilter !== "trash") event.preventDefault();
      }}
      onDrop={(event) => reorderConnection(event, connection.id)}
      onContextMenu={(event) => {
        event.preventDefault();
        setMenuId(connection.id);
      }}
    >
      <button
        className="connection-main"
        aria-disabled={folderFilter === "trash"}
        title={connection.name}
        onClick={(event) => {
          if (event.detail < 2 && folderFilter !== "trash")
            void openConnection(connection);
        }}
      >
        <span className={`protocol-icon ${connection.protocol}`}>
          {connection.protocol === "ssh" ? (
            <Server size={17} />
          ) : connection.protocol === "rdp" ? (
            <Monitor size={17} />
          ) : connection.protocol === "serial" ? (
            <Usb size={17} />
          ) : (
            <TerminalSquare size={17} />
          )}
        </span>
        <span className="connection-copy">
          <strong>{connection.name}</strong>
          <small>
            {needsLocalKey(connection)
              ? "点击补选本机私钥或证书"
              : connection.protocol === "local"
                ? `${connection.username} · 本机默认 Shell`
                : connection.protocol === "telnet"
                  ? `${connection.host}:${connection.port} · 未加密`
                  : connection.protocol === "serial"
                    ? `${connection.host} · ${connection.port} baud`
                    : `${connection.username}@${connection.host}:${connection.port}`}
          </small>
          {folderFilter === "trash" && (
            <small className="deleted-at">
              删除于 {new Date(connection.updatedAt).toLocaleString()}
            </small>
          )}
        </span>
      </button>
      {folderFilter === "trash" ? (
        <IconButton
          icon={RotateCcw}
          label={`恢复 ${connection.name}`}
          className="connection-inline-action"
          onClick={() => void restore(connection)}
        />
      ) : (
        <IconButton
          icon={Star}
          label={
            favoriteIds.has(connection.id)
              ? `取消收藏 ${connection.name}`
              : `收藏 ${connection.name}`
          }
          active={favoriteIds.has(connection.id)}
          className="connection-inline-action favorite-action"
          onClick={() => toggleFavorite(connection.id)}
        />
      )}
      <IconButton
        icon={MoreHorizontal}
        label={`${connection.name}操作`}
        aria-expanded={menuId === connection.id}
        className="connection-more"
        onClick={() =>
          setMenuId(menuId === connection.id ? null : connection.id)
        }
      />
      {menuId === connection.id && (
        <div
          className="context-menu"
          ref={(menu) => {
            if (!menu) return;
            const container = menu.closest(".connection-list");
            if (!container) return;
            const bounds = container.getBoundingClientRect();
            const rect = menu.getBoundingClientRect();
            if (rect.bottom > bounds.bottom)
              container.scrollTop +=
                ((rect.bottom - bounds.bottom) * container.clientHeight) /
                  bounds.height +
                4;
          }}
        >
          {folderFilter === "trash" ? (
            <button onClick={() => void purge(connection)} className="danger">
              <Trash2 size={14} />
              永久删除
            </button>
          ) : (
            <>
              <button
                onClick={() => {
                  openConnectionEditor(connection);
                  setMenuId(null);
                }}
              >
                <Edit3 size={14} />
                编辑
              </button>
              <button onClick={() => void duplicate(connection)}>
                <Copy size={14} />
                复制连接
              </button>
              <button onClick={() => void move(connection)}>
                <FolderInput size={14} />
                移动到文件夹
              </button>
              <button onClick={() => void exportOne(connection)}>
                <Share size={14} />
                安全导出
              </button>
              {connection.protocol === "ssh" && (
                <>
                  <button
                    onClick={() => {
                      setDiagnosticConnection(connection);
                      setMenuId(null);
                    }}
                  >
                    <Stethoscope size={14} />
                    连接诊断
                  </button>
                  <button
                    onClick={() => {
                      setTunnelConnection(connection);
                      setMenuId(null);
                    }}
                  >
                    <Network size={14} />
                    端口转发
                  </button>
                </>
              )}
              <button onClick={() => remove(connection)} className="danger">
                <Trash2 size={14} />
                删除
              </button>
            </>
          )}
        </div>
      )}
    </div>
  );
  const renderGroup = (id: string | null) => {
    const entries = groups.get(id);
    return entries?.length ? (
      <div role="list">{entries.map(renderConnection)}</div>
    ) : null;
  };
  return (
    <aside className="connections-sidebar">
      <div className="sidebar-title">
        <div>
          <h1>连接</h1>
        </div>
        <div className="sidebar-actions">
          <IconButton
            icon={Download}
            label="导入连接"
            disabled={importer.busy || importer.active}
            onClick={() => void importer.choose()}
          />
          <IconButton
            icon={Plus}
            label="新建连接"
            onClick={() => openConnectionEditor()}
          />
        </div>
      </div>
      {importer.status && (
        <p className="import-result" role="status">
          {importer.status}
        </p>
      )}
      <div className="library-search">
        <label className="search-box">
          <Search size={16} />
          <input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="搜索主机、标签…"
            aria-label="搜索连接"
          />
        </label>
        <label
          className={`protocol-filter${protocolFilter === "all" ? "" : " selected"}`}
          title="按协议筛选"
        >
          <ListFilter size={16} />
          {protocolFilter !== "all" && (
            <span>
              {protocolFilter === "local"
                ? "本地"
                : protocolFilter.toUpperCase()}
            </span>
          )}
          <select
            aria-label="协议筛选"
            value={protocolFilter}
            onChange={(event) =>
              setProtocolFilter(event.target.value as typeof protocolFilter)
            }
          >
            <option value="all">全部</option>
            <option value="ssh">SSH</option>
            <option value="rdp">RDP</option>
            <option value="local">本地 Shell</option>
            <option value="telnet">Telnet</option>
            <option value="serial">Serial</option>
          </select>
        </label>
      </div>
      <div className="library-tabs" role="group" aria-label="连接视图">
        <button
          aria-pressed={folderFilter === "all"}
          aria-label={`所有连接 ${connections.length}`}
          onClick={() => setFolderFilter("all")}
        >
          全部
        </button>
        <button
          aria-pressed={folderFilter === "favorites"}
          onClick={() => setFolderFilter("favorites")}
        >
          收藏
        </button>
        <button
          aria-pressed={folderFilter === "recent"}
          aria-label="最近连接"
          onClick={() => setFolderFilter("recent")}
        >
          最近
        </button>
      </div>
      <div className="connection-list" key={folderFilter}>
        {grouped ? (
          <>
            <ConnectionFolderTree
              folders={folders}
              activeId={folderFilter}
              expanded={expanded}
              counts={counts}
              renderConnections={renderGroup}
              onSelect={setFolderFilter}
              onToggle={toggleFolder}
              onRename={(folder) => void renameFolder(folder)}
              onDelete={(folder) => void deleteFolder(folder)}
              onDropConnection={(event, id) => void dropConnection(event, id)}
            />
            <button
              className="library-section"
              aria-expanded={!collapsedFolders.has("ungrouped")}
              onClick={() => toggleFolder("ungrouped")}
              onDragOver={(event) => event.preventDefault()}
              onDrop={(event) => void dropConnection(event, null)}
            >
              <Folder size={16} />
              未分组<span>{groups.get(null)?.length ?? 0}</span>
              <ChevronRight size={14} />
            </button>
            {!collapsedFolders.has("ungrouped") && renderGroup(null)}
          </>
        ) : (
          <>
            {!["all", "favorites", "recent"].includes(folderFilter) && (
              <button
                className="library-section"
                onClick={() => setFolderFilter("all")}
              >
                <ChevronRight className="back" size={16} />
                {folderFilter === "trash"
                  ? "已删除项目"
                  : folders.find((f) => f.id === folderFilter)?.name}
                <span>返回全部</span>
              </button>
            )}
            <div role="list">{filtered.map(renderConnection)}</div>
          </>
        )}
        {!filtered.length && (
          <div className="empty-sidebar">
            <CircleOff size={24} />
            <span>
              {folderFilter === "trash"
                ? "没有已删除的连接"
                : folderFilter === "favorites" && !favoriteIds.size
                  ? "点击星标收藏连接"
                  : "没有匹配的连接"}
            </span>
          </div>
        )}
        {folderFilter !== "trash" && (
          <button
            className="library-section trash"
            onClick={() => {
              setQuery("");
              setProtocolFilter("all");
              setFolderFilter("trash");
            }}
          >
            <Trash2 size={16} />
            已删除项目
          </button>
        )}
      </div>
      <div
        className="security-note"
        title={`凭据存于${platform.credentialStoreName}`}
      >
        <ShieldCheck size={15} />
        <span>主机指纹严格校验</span>
      </div>
      {tunnelConnection && (
        <TunnelManager
          connection={tunnelConnection}
          onClose={() => setTunnelConnection(null)}
          onError={setError}
        />
      )}
      {diagnosticConnection && (
        <ConnectionDiagnostics
          connection={diagnosticConnection}
          onClose={() => setDiagnosticConnection(null)}
          onError={setError}
          onEdit={() => {
            const connection = diagnosticConnection;
            setDiagnosticConnection(null);
            openConnectionEditor(connection);
          }}
        />
      )}
      {importer.panel}
    </aside>
  );
}

function readStoredIds(key: string): string[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(value)
      ? value.filter((item): item is string => typeof item === "string")
      : [];
  } catch {
    return [];
  }
}
