import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { Eye, EyeOff } from "lucide-react";
import { api, type ImportSource, type ImportPolicy } from "../../lib/api";
import { errorMessage } from "../../lib/format";
import type { ImportPreview, ImportSummary } from "../../generated/ipc";
import { Modal } from "../../components/Modal";
import "./connection-import.css";

export function describeImport(summary: ImportSummary) {
  return [
    `新增 ${summary.added} 条`,
    summary.replaced && `覆盖 ${summary.replaced} 条`,
    summary.copied && `保留副本 ${summary.copied} 条`,
    summary.skipped && `跳过 ${summary.skipped} 条`,
    summary.missingKeys && `${summary.missingKeys} 条需补选私钥或证书`,
    summary.missingPasswords && `${summary.missingPasswords} 条需补填密码`,
    summary.missingReferences &&
      `${summary.missingReferences} 处分组或代理需要重新关联`,
    summary.incompatible && `跳过 ${summary.incompatible} 个不兼容的串口`,
  ]
    .filter(Boolean)
    .join("，");
}

export function useConnectionImport(
  onChanged: () => Promise<void>,
  onError: (message: string) => void,
  modal = false,
) {
  const [source, setSource] = useState<ImportSource | null>(null);
  const [plan, setPlan] = useState<ImportPreview | null>(null);
  const [password, setPassword] = useState("");
  const [visible, setVisible] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  const [policy, setPolicy] = useState<ImportPolicy>("skip");

  const reset = () => {
    setSource(null);
    setPlan(null);
    setPassword("");
    setVisible(false);
    setError("");
    setPolicy("skip");
  };
  const inspect = async (next: ImportSource, secret?: string) => {
    setBusy(true);
    setError("");
    setStatus("");
    try {
      const preview = await api.previewConnections(next, secret);
      setSource(next);
      setPlan(preview);
      setVisible(false);
    } catch (reason) {
      const message = errorMessage(reason);
      if (message.includes("口令") && next.path) {
        setSource(next);
        if (secret) setError(message);
      } else {
        reset();
        onError(message);
      }
    } finally {
      setBusy(false);
    }
  };
  const choose = async () => {
    if (!api.isDesktop()) {
      onError("导入需要运行 CNshell 桌面版");
      return;
    }
    setBusy(true);
    try {
      const path = await open({
        multiple: false,
        filters: [{ name: "CNshell 备份", extensions: ["json"] }],
      });
      if (path) await inspect({ path });
    } catch (reason) {
      onError(errorMessage(reason));
    } finally {
      setBusy(false);
    }
  };
  const apply = async () => {
    if (!source || !plan || busy) return;
    if (
      policy === "replace" &&
      plan.conflicts.length &&
      !confirm(
        "将覆盖同 ID 连接并恢复同 ID 的已删除项目。自动快照仅保存配置，无法找回被替换的密码。确认继续？",
      )
    )
      return;
    setBusy(true);
    setError("");
    try {
      const summary = await api.importConnections(
        source,
        plan.revision,
        policy,
        password || undefined,
      );
      reset();
      setStatus("导入完成，" + describeImport(summary));
      await onChanged().catch((reason) =>
        onError("导入已完成，刷新失败。" + errorMessage(reason)),
      );
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      setBusy(false);
    }
  };
  const close = () => {
    if (!busy) reset();
  };
  const panel = source && (
    <form
      className="backup-passphrase-panel connection-import"
      onSubmit={(event) => {
        event.preventDefault();
        if (busy) return;
        if (plan) void apply();
        else if (password) void inspect(source, password);
      }}
    >
      {plan ? (
        <>
          <strong>导入预览</strong>
          <span>
            新增 {plan.names.length} 条 · 同 ID {plan.conflicts.length} 条 ·
            其中已删除 {plan.deletedCount} 条
          </span>
          <small>
            备份包含 {plan.folderCount} 个分组、{plan.proxyCount} 个代理、
            {plan.credentialCount} 份凭据。已有分组和代理优先保留本机配置。
          </small>
          {plan.missingKeys > 0 && (
            <small>{plan.missingKeys} 条连接需在本机重新选择私钥或证书。</small>
          )}
          {plan.incompatible > 0 && (
            <small>将跳过 {plan.incompatible} 个不兼容的串口设备。</small>
          )}
          {plan.names.length > 0 && (
            <details>
              <summary>查看新增连接</summary>
              <p>{plan.names.join("、")}</p>
            </details>
          )}
          {plan.conflicts.length > 0 && (
            <>
              <details open>
                <summary>查看同 ID 连接</summary>
                <p>{plan.conflicts.join("、")}</p>
              </details>
              <label>
                同 ID 处理方式
                <select
                  value={policy}
                  disabled={busy}
                  onChange={(event) =>
                    setPolicy(event.target.value as ImportPolicy)
                  }
                >
                  <option value="skip">跳过，保留本地及回收站状态</option>
                  <option value="copy">保留双方，相同内容跳过</option>
                  <option value="replace">覆盖，并恢复同 ID 已删除项目</option>
                </select>
              </label>
            </>
          )}
          <small>
            导入前自动保留本机配置快照。快照不含密码、私钥文件或本地目录授权。
          </small>
        </>
      ) : (
        <>
          <strong>输入加密备份口令</strong>
          <small>{source.path?.split(/[\\/]/).at(-1)}</small>
          <label>
            <span>备份口令</span>
            <div className="backup-secret-field">
              <input
                autoFocus
                data-modal-initial-focus
                type={visible ? "text" : "password"}
                autoComplete="current-password"
                value={password}
                disabled={busy}
                onChange={(event) => {
                  setPassword(event.target.value);
                  setError("");
                }}
              />
              <button
                type="button"
                className="backup-visibility-toggle"
                aria-label={visible ? "隐藏口令" : "显示口令"}
                onClick={() => setVisible(!visible)}
              >
                {visible ? <EyeOff size={14} /> : <Eye size={14} />}
              </button>
            </div>
          </label>
        </>
      )}
      {error && <div role="alert">{error}</div>}
      <div className="backup-passphrase-actions">
        <button
          type="button"
          className="button secondary"
          disabled={busy}
          onClick={close}
        >
          取消
        </button>
        <button
          type="submit"
          className="button primary"
          disabled={busy || (!plan && !password)}
        >
          {busy ? "处理中…" : plan ? "确认导入" : "解密并预览"}
        </button>
      </div>
    </form>
  );
  return {
    choose,
    inspect,
    active: !!source,
    busy,
    status,
    clearStatus: () => setStatus(""),
    panel:
      panel && modal ? (
        <Modal title={plan ? "导入预览" : "导入加密备份"} onClose={close}>
          {panel}
        </Modal>
      ) : (
        panel
      ),
  };
}
