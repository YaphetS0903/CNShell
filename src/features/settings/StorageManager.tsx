import { useState } from "react";
import { api } from "../../lib/api";
import { formatBytes, errorMessage } from "../../lib/format";

const key = "cnshell-session-log-preferences";
function preference() {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "{}") ?? {};
  } catch {
    return {};
  }
}
const size = (v: number | null) => (v === null ? "未能统计" : formatBytes(v));
export function StorageManager() {
  const [days, setDays] = useState<number>(
    () => preference().retentionDays ?? 30,
  );
  const [mb, setMb] = useState<number>(() => preference().maxTotalMb ?? 500);
  const [data, set] = useState<Awaited<
    ReturnType<typeof api.storageReport>
  > | null>(null);
  const [busy, lock] = useState(false),
    [error, report] = useState(""),
    [result, notice] = useState("");
  const valid =
    Number.isInteger(days) &&
    days >= 1 &&
    days <= 3650 &&
    Number.isInteger(mb) &&
    mb >= 10 &&
    mb <= 20480;
  async function inspect(apply = false) {
    if (busy || !valid) return;
    if (
      apply &&
      (!data ||
        !confirm(
          "仅删除本机 " +
            data.logs.files +
            " 份已停止记录的会话日志（" +
            formatBytes(data.logs.removable) +
            "）。此操作不可撤销，确认清理？",
        ))
    )
      return;
    lock(true);
    report("");
    notice("");
    try {
      if (apply && data) {
        const { logs } = await api.storageReport(days, mb, data.logs.plan);
        notice(
          "已释放 " +
            formatBytes(logs.freed) +
            "，跳过 " +
            logs.skipped +
            " 份。",
        );
      }
      set(await api.storageReport(days, mb));
    } catch (e) {
      report(errorMessage(e));
      set(null);
    } finally {
      lock(false);
    }
  }
  return (
    <details
      className="ops-host"
      onToggle={(e) => {
        if (e.currentTarget.open) void inspect();
      }}
    >
      <summary>存储管理</summary>
      <div className="ops">
        <p>
          只清理本机已停止的 CNshell
          会话日志。先按天数，再按容量从最旧的开始清理。保存规则后，下次开始记录时自动执行。
        </p>
        <fieldset disabled={busy}>
          <div className="ops-row">
            <label>
              保留天数
              <input
                type="number"
                min={1}
                max={3650}
                value={days || ""}
                onChange={(e) => {
                  setDays(+e.target.value);
                  set(null);
                }}
              />
            </label>
            <label>
              容量上限（MiB）
              <input
                type="number"
                min={10}
                max={20480}
                value={mb || ""}
                onChange={(e) => {
                  setMb(+e.target.value);
                  set(null);
                }}
              />
            </label>
            <button
              type="button"
              disabled={!valid}
              onClick={() => {
                try {
                  localStorage.setItem(
                    key,
                    JSON.stringify({
                      ...preference(),
                      retentionDays: days,
                      maxTotalMb: mb,
                    }),
                  );
                  notice("规则已保存");
                } catch (e) {
                  report(errorMessage(e));
                }
              }}
            >
              保存规则
            </button>
            <button
              type="button"
              disabled={!valid}
              onClick={() => void inspect()}
            >
              预览清理
            </button>
          </div>
          {!valid && (
            <p role="alert">
              天数须为 1 至 3650，容量须为 10 至 20480 MiB，均为整数。
            </p>
          )}
          {data && (
            <>
              <p>
                日志 {data.logs.count} 份 · {size(data.logs.bytes)} · 正在记录{" "}
                {data.logs.active} 份
              </p>
              <p>
                命令历史 {data.history} 条 · 传输记录 {data.transfers} 条
              </p>
              <p>
                预览缓存 {size(data.preview)} · 外部编辑缓存 {size(data.editor)}
                （仅统计）
              </p>
              <button
                type="button"
                disabled={!data.logs.files}
                onClick={() => void inspect(true)}
              >
                清理 {data.logs.files} 份日志 · {size(data.logs.removable)}
              </button>
            </>
          )}
        </fieldset>
        {busy && <p>正在统计…</p>}
        {error && <p role="alert">{error}</p>}
        {result && <p role="status">{result}</p>}
      </div>
    </details>
  );
}
