import { useState } from "react";
import { Star } from "lucide-react";
import { IconButton } from "../../components/IconButton";
import { Modal } from "../../components/Modal";
import { api } from "../../lib/api";
import { workspaceRuntime, shellQuote } from "../../lib/workspace-runtime";
import { readPlaces, writePlaces, validDirectory } from "./places";
import type { TerminalSession } from "../../types";
import { errorMessage } from "../../lib/format";

export function DirectoryPlaces({
  session,
  path,
  navigate,
}: {
  session: TerminalSession;
  path: string;
  navigate: (path: string) => void;
}) {
  const [open, show] = useState(false);
  const id = session.connectionId;
  const [places, set] = useState(() => readPlaces(id));
  const [error, report] = useState("");
  const cwd = workspaceRuntime.cwdBySession.get(session.id);
  function change(patch: Partial<typeof places>) {
    try {
      set(writePlaces(id, patch));
      report("");
    } catch (e) {
      report(errorMessage(e));
    }
  }
  function jump(to: string) {
    navigate(to);
    show(false);
  }
  function toggle(p: string) {
    if (places.stars.includes(p))
      change({ stars: places.stars.filter((s) => s !== p) });
    else if (places.stars.length >= 50) report("每个连接最多收藏 50 个目录");
    else change({ stars: [p, ...places.stars] });
  }
  async function send() {
    if (!validDirectory(path) || session.status !== "online") return;
    const cmd = "cd -- " + shellQuote(path);
    if (
      !confirm(
        "请确认 " +
          session.title +
          " 的终端正停在空白 Shell 提示符。\n将发送并执行 " +
          cmd,
      )
    )
      return;
    try {
      await api.terminalInput(session.id, cmd + "\n");
      show(false);
    } catch (e) {
      report(errorMessage(e));
    }
  }
  return (
    <>
      <IconButton
        icon={Star}
        label="目录收藏与最近访问"
        onClick={() => {
          report("");
          set(readPlaces(id));
          show(true);
        }}
      />
      {open && (
        <Modal title={"目录 · " + session.title} onClose={() => show(false)}>
          <div className="ops">
            <p>{path}</p>
            <div className="ops-row">
              <button
                disabled={!validDirectory(path)}
                onClick={() => toggle(path)}
              >
                {places.stars.includes(path) ? "取消收藏" : "收藏当前目录"}
              </button>
              <button
                disabled={!validDirectory(cwd)}
                onClick={() => {
                  if (cwd) jump(cwd);
                }}
              >
                打开终端目录
              </button>
              <button
                disabled={!validDirectory(path) || session.status !== "online"}
                onClick={() => void send()}
              >
                让终端进入此目录
              </button>
            </div>
            <label>
              <input
                type="checkbox"
                checked={places.follow}
                onChange={(e) => change({ follow: e.target.checked })}
              />{" "}
              跟随终端报告的目录（需要 Shell 支持 OSC 7）
            </label>
            {error && <p role="alert">{error}</p>}
            {(["stars", "recent"] as const).map((k) => (
              <div key={k}>
                <div className="ops-row">
                  <strong>{k === "stars" ? "收藏" : "最近访问"}</strong>
                  {k === "recent" && (
                    <button onClick={() => change({ recent: [] })}>
                      清空最近访问
                    </button>
                  )}
                </div>
                <div className="ops-scroll">
                  {places[k].map((p) => (
                    <div className="ops-row" key={p}>
                      <button onClick={() => jump(p)}>{p}</button>
                      {k === "stars" && (
                        <button onClick={() => toggle(p)}>移除</button>
                      )}
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        </Modal>
      )}
    </>
  );
}
