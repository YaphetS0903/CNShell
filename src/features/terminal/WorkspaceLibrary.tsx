import { useState, useEffect } from "react";
import { Modal } from "../../components/Modal";
import { api } from "../../lib/api";
import { errorMessage } from "../../lib/format";
import type { WorkspaceSnapshot } from "../../lib/workspace-persistence";
import {
  readLibrary,
  saveVersion,
  type SavedWorkspace,
} from "../../lib/workspace-library";
import { useAppStore } from "../../store/app-store";
export default function WorkspaceLibrary({
  onClose,
  capture,
  restore,
}: {
  onClose: () => void;
  capture: () => WorkspaceSnapshot;
  restore: (s: WorkspaceSnapshot) => Promise<void>;
}) {
  const [items, setItems] = useState<SavedWorkspace[] | null>(null);
  const connections = useAppStore((s) => s.connections);
  const [error, setError] = useState(""),
    [busy, setBusy] = useState(false),
    [name, setName] = useState(""),
    [selected, select] = useState(""),
    [index, setIndex] = useState(0);
  useEffect(() => {
    let live = true;
    void api
      .loadLibrary()
      .then(readLibrary)
      .then((data) => {
        if (live) setItems(data);
      })
      .catch((e) => {
        if (live) setError(errorMessage(e));
      });
    return () => {
      live = false;
    };
  }, []);
  const item = items?.find((i) => i.name === selected);
  const version = item?.versions[index];
  function choose(name: string) {
    select(name);
    setName(name);
    setIndex(0);
  }
  async function write(action: "create" | "update" | "delete" | "rename") {
    if (!items || busy) return;
    setError("");
    setBusy(true);
    try {
      const next = name.trim();
      if (
        action === "delete" &&
        !confirm(
          "删除工作区「" + selected + "」及全部历史版本？已打开的会话将保留。",
        )
      )
        return;
      if (action === "rename" && (!next || items.some((i) => i.name === next)))
        throw Error("请输入未使用的新名称");
      const data =
        action === "delete"
          ? items.filter((i) => i !== item)
          : action === "rename"
            ? items.map((i) => (i === item ? { ...i, name: next } : i))
            : saveVersion(
                items,
                next,
                capture(),
                action === "update" ? selected : undefined,
              );
      await api.saveLibrary(data);
      setItems(data);
      choose(action === "delete" ? "" : next);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal
      title="工作区管理"
      onClose={() => {
        if (!busy) onClose();
      }}
    >
      <div className="ops">
        <p>
          保存在本机，最多 30 个工作区，每个保留最近 5 版。记录 SSH 和 Mosh
          标签、目录和布局，不保存终端内容。
        </p>
        {error && <p role="alert">{error}</p>}
        {items && (
          <fieldset disabled={busy}>
            <div className="ops-row">
              <select
                aria-label="工作区"
                value={selected}
                onChange={(e) => choose(e.target.value)}
              >
                <option value="">新建工作区</option>
                {items.map((i) => (
                  <option key={i.name}>{i.name}</option>
                ))}
              </select>
              <input
                aria-label="工作区名称"
                placeholder="工作区名称"
                maxLength={48}
                value={name}
                onChange={(e) => setName(e.target.value)}
              />
              {!item ? (
                <button onClick={() => void write("create")}>
                  保存当前工作区
                </button>
              ) : (
                <>
                  <button
                    disabled={name.trim() === selected}
                    onClick={() => void write("rename")}
                  >
                    重命名
                  </button>
                  <button onClick={() => void write("delete")}>删除</button>
                </>
              )}
            </div>
            {item && version && (
              <>
                <div className="ops-row">
                  <select
                    aria-label="版本"
                    value={index}
                    onChange={(e) => setIndex(+e.target.value)}
                  >
                    {item.versions.map((v, i) => (
                      <option key={i} value={i}>
                        {i === 0 ? "最新 · " : "历史 · "}
                        {new Date(v.at).toLocaleString()}
                      </option>
                    ))}
                  </select>
                  <button
                    disabled={name.trim() !== selected}
                    onClick={() => void write("update")}
                  >
                    将当前布局存为新版
                  </button>
                </div>
                <div className="ops-scroll">
                  {version.snapshot.sessions.map((e) => (
                    <p key={e.id}>
                      {connections.find(
                        (c) => c.id === e.connectionId && c.protocol === "ssh",
                      )?.name ?? "连接已移除，将跳过"}{" "}
                      · {e.cwd || "默认目录"}
                      {e.filePath && " · 文件 " + e.filePath}
                    </p>
                  ))}
                </div>
                <button
                  className="primary"
                  onClick={() => {
                    const snapshot = version.snapshot;
                    onClose();
                    void restore(snapshot);
                  }}
                >
                  打开此版本，保留现有标签
                </button>
              </>
            )}
          </fieldset>
        )}
      </div>
    </Modal>
  );
}
