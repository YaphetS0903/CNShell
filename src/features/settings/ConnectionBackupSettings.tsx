import {
  Download,
  History,
  Eye,
  EyeOff,
  KeyRound,
  ShieldAlert,
  Upload,
} from "lucide-react";
import { save } from "@tauri-apps/plugin-dialog";
import { type FormEvent, useState } from "react";
import { api } from "../../lib/api";
import { errorMessage } from "../../lib/format";

import { useConnectionImport } from "../connections/useConnectionImport";
import type { ConnectionSnapshot } from "../../generated/ipc";
import { useSettingsModuleDraftState } from "./settings-module-draft";

export function ConnectionBackupSettings({
  onChanged,
  onError,
}: {
  onChanged: () => Promise<void>;
  onError: (message: string) => void;
}) {
  const [status, setStatus] = useState("");
  const [busy, setBusy] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [history, setHistory] = useState<ConnectionSnapshot[] | null>(null);
  const importer = useConnectionImport(async () => {
    setHistory(null);
    await onChanged();
  }, onError);
  useSettingsModuleDraftState(exporting || importer.active);
  const blocked = busy || importer.busy || importer.active;
  const [passphrase, setPassphrase] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [showPassphrase, setShowPassphrase] = useState(false);
  const [passphraseError, setPassphraseError] = useState("");
  const clearPassphrase = () => {
    setPassphrase("");
    setConfirmation("");
    setShowPassphrase(false);
    setPassphraseError("");
  };

  const closePassphraseForm = () => {
    clearPassphrase();
    setExporting(false);
  };

  const exportData = async () => {
    if (!api.isDesktop()) {
      onError("导出需要运行桌面版");
      return;
    }
    closePassphraseForm();
    importer.clearStatus();
    setBusy(true);
    try {
      const path = await save({
        defaultPath: "CNshell-connections.cnshell.json",
      });
      if (!path) return;
      await api.exportConnections(path, false);
      setStatus("已导出连接资料（不含凭据）");
    } catch (error) {
      onError(errorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const startEncryptedExport = () => {
    if (!api.isDesktop()) {
      onError("导出需要运行桌面版");
      return;
    }
    clearPassphrase();
    setExporting(true);
    setStatus("");
    importer.clearStatus();
  };

  const exportEncrypted = async (event: FormEvent) => {
    event.preventDefault();
    if (Array.from(passphrase).length < 8) {
      setPassphraseError("请输入至少 8 位口令");
      return;
    }
    if (passphrase !== confirmation) {
      setPassphraseError("两次输入的口令不一致");
      return;
    }
    setPassphraseError("");
    setBusy(true);
    try {
      const path = await save({
        defaultPath: "CNshell-connections-encrypted.cnshell.json",
      });
      if (!path) return;
      await api.exportConnections(path, true, passphrase);
      closePassphraseForm();
      setStatus("已导出含凭据的加密备份");
    } catch (error) {
      onError(errorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const showHistory = async () => {
    if (history) {
      setHistory(null);
      return;
    }
    setBusy(true);
    try {
      setHistory(await api.connectionSnapshots());
    } catch (reason) {
      onError(errorMessage(reason));
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="connection-backup-settings" aria-label="连接库备份">
      <h3>
        <ShieldAlert size={16} />
        连接库备份
      </h3>
      <p className="muted-copy">
        可迁移连接、分组、代理和 RDP 设置。普通导出不含密码。含凭据的备份使用
        Argon2id 与 AES-256-GCM 加密，私钥文件与映射目录需在目标电脑重新选择。
      </p>
      <div className="backup-actions">
        <button
          className="button secondary"
          disabled={blocked}
          onClick={() => void exportData()}
        >
          <Upload size={14} />
          导出连接资料
        </button>
        <button
          className="button secondary"
          disabled={blocked}
          onClick={startEncryptedExport}
        >
          <KeyRound size={14} />
          导出含凭据的加密备份
        </button>
        <button
          className="button secondary"
          disabled={blocked}
          onClick={() => {
            closePassphraseForm();
            setStatus("");
            void importer.choose();
          }}
        >
          <Download size={14} />
          导入备份
        </button>
        <button
          className="button secondary"
          disabled={blocked}
          onClick={() => void showHistory()}
          aria-expanded={!!history}
        >
          <History size={14} />
          历史快照
        </button>
      </div>
      {history && !importer.active && (
        <div className="connection-history">
          <small>
            修改或删除连接、删除分组或代理、导入前自动保存，最多保留 10
            份本机配置。快照不含密码，点击可预览恢复。
          </small>
          {!history.length && <small>暂无历史快照</small>}
          {history.map((item) => (
            <button
              key={item.id}
              className="button secondary"
              disabled={blocked}
              onClick={() => {
                closePassphraseForm();
                setStatus("");
                void importer.inspect({ snapshotId: item.id });
              }}
            >
              {new Date(item.createdAt).toLocaleString()} · {item.reason} ·{" "}
              {item.connectionCount} 条
            </button>
          ))}
        </div>
      )}
      {importer.panel}
      {exporting && (
        <form className="backup-passphrase-panel" onSubmit={exportEncrypted}>
          <div className="backup-passphrase-heading">
            <KeyRound size={17} />
            <span>
              <strong>设置加密备份口令</strong>
              <small>此口令用于在另一台电脑解密凭据，请妥善保管。</small>
            </span>
          </div>
          <label>
            <span>导出口令</span>
            <div className="backup-secret-field">
              <input
                autoFocus
                type={showPassphrase ? "text" : "password"}
                value={passphrase}
                onChange={(event) => {
                  setPassphrase(event.target.value);
                  setPassphraseError("");
                }}
                autoComplete="new-password"
                aria-invalid={Boolean(passphraseError)}
                aria-describedby="backup-passphrase-help"
              />
              <button
                type="button"
                className="backup-visibility-toggle"
                aria-label={showPassphrase ? "隐藏口令" : "显示口令"}
                onClick={() => setShowPassphrase((current) => !current)}
              >
                {showPassphrase ? <EyeOff size={14} /> : <Eye size={14} />}
              </button>
            </div>
          </label>
          <label>
            <span>确认口令</span>
            <input
              type={showPassphrase ? "text" : "password"}
              value={confirmation}
              onChange={(event) => {
                setConfirmation(event.target.value);
                setPassphraseError("");
              }}
              autoComplete="new-password"
              aria-invalid={Boolean(passphraseError)}
            />
          </label>
          <div id="backup-passphrase-help" className="backup-passphrase-help">
            {passphraseError ? (
              <span role="alert">{passphraseError}</span>
            ) : (
              <small>
                至少 8 位；CNshell 不会保存或上传此口令。
                首次迁移旧凭据时，macOS
                可能逐条询问钥匙串授权。中断后可继续，已迁移的凭据将集中读取。
              </small>
            )}
          </div>
          <div className="backup-passphrase-actions">
            <button
              type="button"
              className="button secondary"
              disabled={blocked}
              onClick={closePassphraseForm}
            >
              取消
            </button>
            <button type="submit" className="button primary" disabled={blocked}>
              {busy ? "处理中…" : "选择保存位置并导出"}
            </button>
          </div>
        </form>
      )}
      {(importer.status || status) && (
        <p className="muted-copy" role="status">
          {importer.status || status}
        </p>
      )}
    </section>
  );
}
