#[cfg(not(test))]
use crate::ssh::{change_credentials, load_credentials};
use crate::{
    db::Database,
    error::{AppError, AppResult},
    models::{
        ConnectionProfile, ConnectionSnapshot, Folder, ImportPreview, ImportSummary,
        RdpConnectionOptions, SaveConnectionInput, SaveProxyInput, SyncOptions, SyncResult,
    },
    ssh::credential_ref,
};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};
use argon2::Argon2;
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::Utc;
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};
#[cfg(test)]
use tests::{change_credentials, load_credentials};
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ExportConnection {
    id: String,
    folder_id: Option<String>,
    protocol: String,
    name: String,
    host: String,
    port: i64,
    username: String,
    auth_type: String,
    private_key_path: Option<String>,
    #[serde(default)]
    certificate_path: Option<String>,
    host_key_policy: String,
    note: String,
    tags: Vec<String>,
    encoding: String,
    startup_command: Option<String>,
    proxy_id: Option<String>,
    #[serde(default)]
    environment: std::collections::BTreeMap<String, String>,
    credential: Option<String>,
}

impl ExportConnection {
    fn from_profile(profile: ConnectionProfile, credential: Option<String>) -> Self {
        Self {
            id: profile.id,
            folder_id: profile.folder_id,
            protocol: profile.protocol,
            name: profile.name,
            host: profile.host,
            port: profile.port,
            username: profile.username,
            auth_type: profile.auth_type,
            private_key_path: profile.private_key_path,
            certificate_path: profile.certificate_path,
            host_key_policy: profile.host_key_policy,
            note: profile.note,
            tags: profile.tags,
            encoding: profile.encoding,
            startup_command: profile.startup_command,
            proxy_id: profile.proxy_id,
            environment: profile.environment,
            credential,
        }
    }

    fn into_input(self) -> SaveConnectionInput {
        SaveConnectionInput {
            id: self.id,
            folder_id: self.folder_id,
            protocol: self.protocol,
            name: self.name,
            host: self.host,
            port: self.port,
            username: self.username,
            auth_type: self.auth_type,
            private_key_path: self.private_key_path,
            certificate_path: self.certificate_path,
            host_key_policy: self.host_key_policy,
            note: self.note,
            tags: self.tags,
            encoding: self.encoding,
            startup_command: self.startup_command,
            proxy_id: self.proxy_id,
            environment: self.environment,
            credential: self.credential,
        }
    }
}

const MAX_BACKUP: usize = 50 * 1024 * 1024;
const SYNC_FILE: &str = "CNshell-sync.cnshell.json";

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Library {
    connections: Vec<ExportConnection>,
    #[serde(default)]
    folders: Vec<Folder>,
    #[serde(default)]
    proxies: Vec<PortableProxy>,
    #[serde(default)]
    rdp: BTreeMap<String, RdpConnectionOptions>,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortableProxy {
    id: String,
    name: String,
    #[serde(rename = "type")]
    proxy_type: String,
    host: String,
    port: i64,
    username: Option<String>,
    jump_connection_id: Option<String>,
    credential: Option<String>,
}

impl Library {
    async fn collect(db: &Database, secrets: bool, only: Option<&str>) -> AppResult<Self> {
        let mut out = Self::default();
        let mut keys = Vec::new();
        for profile in db.list_connections().await? {
            if only.is_some_and(|id| id != profile.id) {
                continue;
            }
            if secrets
                && profile.has_credential
                && (profile.protocol == "rdp"
                    || (profile.protocol == "ssh"
                        && !matches!(profile.auth_type.as_str(), "sshAgent" | "fido2Agent")))
            {
                keys.push(profile.id.clone());
            }
            if profile.protocol == "rdp"
                && let Some(mut options) = db
                    .load_named_state::<RdpConnectionOptions>(&format!(
                        "cnshell.rdp.{}",
                        profile.id
                    ))
                    .await?
            {
                // These resources are tied to a specific computer and require local consent.
                options.drive_path = None;
                options.display_id = None;
                out.rdp.insert(profile.id.clone(), options);
            }
            out.connections
                .push(ExportConnection::from_profile(profile, None));
        }
        if only.is_none() {
            out.folders = db.folders().await?;
            for proxy in db.proxies().await? {
                if secrets && proxy.has_credential && proxy.proxy_type != "sshJump" {
                    keys.push(format!("proxy:{}", proxy.id));
                }
                out.proxies.push(PortableProxy {
                    id: proxy.id,
                    name: proxy.name,
                    proxy_type: proxy.proxy_type,
                    host: proxy.host,
                    port: proxy.port,
                    username: proxy.username,
                    jump_connection_id: proxy.jump_connection_id,
                    credential: None,
                });
            }
        }
        if !keys.is_empty() {
            let mut values = load_credentials(&keys)?;
            if keys.iter().any(|key| !values.contains_key(key)) {
                return Err(AppError::Storage(
                    "部分已保存的凭据无法读取。请重新保存密码，或选择不含凭据的备份。".into(),
                ));
            }
            for c in &mut out.connections {
                c.credential = values.remove(&c.id);
            }
            for p in &mut out.proxies {
                p.credential = values.remove(&format!("proxy:{}", p.id));
            }
        }
        Ok(out)
    }

    fn has_secrets(&self) -> bool {
        self.connections.iter().any(|c| c.credential.is_some())
            || self.proxies.iter().any(|p| p.credential.is_some())
    }

    fn normalize(&mut self) -> AppResult<()> {
        fn unique<'a>(ids: impl Iterator<Item = &'a str>) -> AppResult<()> {
            let mut seen = HashSet::new();
            for id in ids {
                if id.is_empty() || id.len() > 128 || id.contains(':') || !seen.insert(id) {
                    return Err(AppError::Validation("备份中有重复或无效的记录 ID".into()));
                }
            }
            Ok(())
        }
        unique(self.connections.iter().map(|c| c.id.as_str()))?;
        unique(self.folders.iter().map(|f| f.id.as_str()))?;
        unique(self.proxies.iter().map(|p| p.id.as_str()))?;
        let folders: HashMap<_, _> = self.folders.iter().map(|f| (f.id.as_str(), f)).collect();
        for f in &self.folders {
            if f.name.trim().is_empty() || f.name.len() > 256 {
                return Err(AppError::Validation("备份中分组名称无效".into()));
            }
            let mut parent = f.parent_id.as_deref();
            let mut chain = HashSet::new();
            while let Some(id) = parent {
                if !chain.insert(id) || chain.len() > 256 {
                    return Err(AppError::Validation("分组循环引用或层级过深".into()));
                }
                parent = folders.get(id).and_then(|p| p.parent_id.as_deref());
            }
        }
        for p in &mut self.proxies {
            if p.proxy_type != "sshJump" {
                p.jump_connection_id = None;
            }
            if p.proxy_type == "sshJump" || p.username.as_deref().unwrap_or("").is_empty() {
                p.credential = None;
            }
            crate::db::validate_proxy(&SaveProxyInput {
                id: p.id.clone(),
                name: p.name.clone(),
                proxy_type: p.proxy_type.clone(),
                host: p.host.clone(),
                port: p.port,
                username: p.username.clone(),
                jump_connection_id: p.jump_connection_id.clone(),
                credential: p.credential.clone(),
            })?;
        }
        for c in &mut self.connections {
            if c.protocol == "serial" && !crate::serial::valid_device_path(&c.host) {
                continue;
            }
            if c.protocol == "ssh"
                && matches!(c.auth_type.as_str(), "privateKey" | "sshCertificate")
            {
                for path in [&mut c.private_key_path, &mut c.certificate_path] {
                    if path.as_deref().is_some_and(|s| {
                        s.starts_with(r"\\")
                            || s.starts_with("//")
                            || !Path::new(s).is_absolute()
                            || !Path::new(s).is_file()
                    }) {
                        *path = None;
                    }
                }
            }
            if c.protocol == "rdp"
                && let Some(options) = self.rdp.get_mut(&c.id)
            {
                options.drive_path = None;
                options.display_id = None;
                options.connection_id = c.id.clone();
                crate::rdp::validate_options(options)?;
            }
            crate::db::validate_profile(&c.clone().into_input(), true)?;
            if c.protocol != "rdp"
                && !(c.protocol == "ssh"
                    && matches!(
                        c.auth_type.as_str(),
                        "password" | "privateKey" | "sshCertificate"
                    ))
            {
                c.credential = None;
            }
        }
        // Resolve jump hosts first so a conflict copy keeps its entire route.
        let jumps: HashMap<_, _> = self
            .proxies
            .iter()
            .filter_map(|p| {
                p.jump_connection_id
                    .as_deref()
                    .map(|jump| (p.id.as_str(), jump))
            })
            .collect();
        let routes: HashMap<_, _> = self
            .connections
            .iter()
            .filter_map(|c| {
                c.proxy_id
                    .as_deref()
                    .and_then(|p| jumps.get(p))
                    .map(|&jump| (c.id.as_str(), jump))
            })
            .collect();
        let mut depths = HashMap::new();
        for id in routes.keys() {
            let mut next = *id;
            let mut seen = HashSet::new();
            while let Some(&jump) = routes.get(next) {
                if !seen.insert(next) || seen.len() > 32 {
                    return Err(AppError::Validation("跳板连接循环引用或层级过深".into()));
                }
                next = jump;
            }
            depths.insert(id.to_string(), seen.len());
        }
        self.connections
            .sort_by_key(|c| depths.get(&c.id).copied().unwrap_or_default());
        Ok(())
    }
}

fn needs_key(c: &ExportConnection) -> bool {
    c.protocol == "ssh"
        && ((matches!(c.auth_type.as_str(), "privateKey" | "sshCertificate")
            && c.private_key_path.is_none())
            || (c.auth_type == "sshCertificate" && c.certificate_path.is_none()))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "format")]
enum BackupEnvelope {
    Plain {
        version: u32,
        #[serde(flatten)]
        library: Library,
    },
    Encrypted {
        version: u32,
        kdf: String,
        salt: String,
        nonce: String,
        ciphertext: String,
    },
}

fn internal(e: impl std::fmt::Display) -> AppError {
    AppError::Internal(e.to_string())
}
fn derive_key(passphrase: &str, salt: &[u8]) -> AppResult<[u8; 32]> {
    let mut key = [0_u8; 32];
    Argon2::default()
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(internal)?;
    Ok(key)
}

fn encode(library: Library, password: Option<&str>) -> AppResult<Vec<u8>> {
    let envelope = if let Some(password) = password {
        if password.chars().count() < 8 {
            return Err(AppError::Validation("口令至少需要 8 位".into()));
        }
        let clear = zeroize::Zeroizing::new(serde_json::to_vec(&library).map_err(internal)?);
        let mut salt = [0u8; 16];
        let mut nonce = [0u8; 12];
        OsRng.fill_bytes(&mut salt);
        OsRng.fill_bytes(&mut nonce);
        let key = zeroize::Zeroizing::new(derive_key(password, &salt)?);
        let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(internal)?;
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce), clear.as_slice())
            .map_err(internal)?;
        BackupEnvelope::Encrypted {
            version: 2,
            kdf: "argon2id+aes-256-gcm".into(),
            salt: STANDARD.encode(salt),
            nonce: STANDARD.encode(nonce),
            ciphertext: STANDARD.encode(ciphertext),
        }
    } else {
        if library.has_secrets() {
            return Err(AppError::Validation("普通备份不得包含凭据".into()));
        }
        BackupEnvelope::Plain {
            version: 2,
            library,
        }
    };
    let bytes = serde_json::to_vec_pretty(&envelope).map_err(internal)?;
    if bytes.len() > MAX_BACKUP {
        return Err(AppError::Validation("备份文件不能超过 50 MB".into()));
    }
    Ok(bytes)
}

fn decode(bytes: &[u8], passphrase: Option<&str>, sync: bool) -> AppResult<Library> {
    if bytes.len() > MAX_BACKUP {
        return Err(AppError::Validation("备份文件不能超过 50 MB".into()));
    }
    let envelope: BackupEnvelope =
        serde_json::from_slice(bytes).map_err(|_| AppError::Validation("备份文件无效".into()))?;
    let invalid = || AppError::Validation("备份内容损坏".into());
    match envelope {
        BackupEnvelope::Plain {
            version: 1 | 2,
            library,
        } if !sync && !library.has_secrets() => Ok(library),
        BackupEnvelope::Plain { .. } => Err(AppError::Validation(
            "不支持的普通备份，凭据和同步必须使用加密备份".into(),
        )),
        BackupEnvelope::Encrypted {
            version,
            kdf,
            salt,
            nonce,
            ciphertext,
        } if matches!(version, 1 | 2) && kdf == "argon2id+aes-256-gcm" => {
            let password = passphrase
                .filter(|p| !p.is_empty())
                .ok_or_else(|| AppError::Validation("该备份已加密，请输入导出口令".into()))?;
            let salt = STANDARD.decode(salt).map_err(|_| invalid())?;
            let nonce = STANDARD.decode(nonce).map_err(|_| invalid())?;
            if nonce.len() != 12 || salt.len() != 16 {
                return Err(invalid());
            }
            let ciphertext = STANDARD.decode(ciphertext).map_err(|_| invalid())?;
            let key = zeroize::Zeroizing::new(derive_key(password, &salt)?);
            let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(internal)?;
            let clear = zeroize::Zeroizing::new(
                cipher
                    .decrypt(Nonce::from_slice(&nonce), ciphertext.as_slice())
                    .map_err(|_| AppError::Authentication("导出口令错误或备份已损坏".into()))?,
            );
            if version == 1 {
                Ok(Library {
                    connections: serde_json::from_slice(&clear).map_err(|_| invalid())?,
                    ..Default::default()
                })
            } else {
                serde_json::from_slice(&clear).map_err(|_| invalid())
            }
        }
        _ => Err(AppError::Validation("不支持的备份版本".into())),
    }
}

fn read_file(path: &Path) -> AppResult<Vec<u8>> {
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_BACKUP as u64 {
        return Err(AppError::Validation("请选择不超过 50 MB 的备份文件".into()));
    }
    Ok(std::fs::read(path)?)
}

fn write_file(path: &Path, bytes: &[u8]) -> AppResult<()> {
    use std::io::Write;
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub async fn export(
    db: &Database,
    path: &str,
    include_secrets: bool,
    passphrase: Option<&str>,
) -> AppResult<()> {
    let password = if include_secrets {
        Some(
            passphrase
                .filter(|s| s.chars().count() >= 8)
                .ok_or_else(|| AppError::Validation("口令至少需要 8 位".into()))?,
        )
    } else {
        None
    };
    let library = Library::collect(db, include_secrets, None).await?;
    write_file(Path::new(path), &encode(library, password)?)
}

pub async fn export_one(db: &Database, id: &str, path: &str) -> AppResult<()> {
    let library = Library::collect(db, false, Some(id)).await?;
    if library.connections.is_empty() {
        return Err(AppError::NotFound(id.into()));
    }
    write_file(Path::new(path), &encode(library, None)?)
}

pub fn same_sync(left: &[u8], right: &[u8], passphrase: &str) -> bool {
    matches!((decode(left,Some(passphrase),true),decode(right,Some(passphrase),true)),(Ok(a),Ok(b)) if a==b)
}

pub async fn sync_write(
    db: &Database,
    folder: &str,
    passphrase: &str,
    options: &SyncOptions,
) -> AppResult<SyncResult> {
    let folder = Path::new(folder);
    if !options.include_hosts {
        return Err(AppError::Validation(
            "请先勾选同步主机资料，已阻止生成空同步包".into(),
        ));
    }
    if !folder.is_dir() || passphrase.chars().count() < 8 {
        return Err(AppError::Validation(
            "请选择同步目录并输入至少 8 位口令".into(),
        ));
    }
    let mut library = Library::collect(db, options.include_credentials, None).await?;
    if library.connections.is_empty() {
        return Err(AppError::Validation("连接库为空，已阻止覆盖同步包".into()));
    }
    if !options.include_private_key_paths {
        for c in &mut library.connections {
            c.private_key_path = None;
            c.certificate_path = None;
        }
    }
    let target = folder.join(SYNC_FILE);
    let mut result = SyncResult {
        path: target.to_string_lossy().into_owned(),
        connection_count: library.connections.len(),
        conflict_copy: None,
        encrypted: true,
        summary: None,
    };
    if target.exists() {
        let existing = read_file(&target)?;
        if decode(&existing, Some(passphrase), true).is_ok_and(|old| old == library) {
            return Ok(result);
        }
        let conflict = folder.join(format!(
            "CNshell-sync.conflict-{}-{}.cnshell.json",
            Utc::now().format("%Y%m%d-%H%M%S"),
            Uuid::new_v4()
        ));
        write_file(&conflict, &existing)?;
        result.conflict_copy = Some(conflict.to_string_lossy().into_owned());
    }
    write_file(&target, &encode(library, Some(passphrase))?)?;
    Ok(result)
}

// Keep a short, local-only history. Never put keychain entries into SQLite.
async fn snapshot_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    library: &Library,
    reason: &str,
) -> AppResult<()> {
    if library.connections.is_empty() && library.folders.is_empty() && library.proxies.is_empty() {
        return Ok(());
    }
    let payload = String::from_utf8(encode(library.clone(), None)?).map_err(internal)?;
    let last: Option<String> =
        sqlx::query_scalar("SELECT payload FROM connection_snapshots ORDER BY rowid DESC LIMIT 1")
            .fetch_optional(&mut **tx)
            .await?;
    if last.as_ref() == Some(&payload) {
        return Ok(());
    }
    sqlx::query("INSERT INTO connection_snapshots(id,created_at,reason,connection_count,payload) VALUES(?,?,?,?,?)")
        .bind(Uuid::new_v4().to_string()).bind(Utc::now().to_rfc3339()).bind(reason)
        .bind(library.connections.len() as i64).bind(payload).execute(&mut **tx).await?;
    sqlx::query("DELETE FROM connection_snapshots WHERE rowid NOT IN (SELECT rowid FROM connection_snapshots ORDER BY rowid DESC LIMIT 10)").execute(&mut **tx).await?;
    Ok(())
}

pub async fn snapshot(db: &Database, reason: &str) -> AppResult<()> {
    let library = Library::collect(db, false, None).await?;
    let mut tx = db.pool.begin().await?;
    snapshot_in(&mut tx, &library, reason).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn history(db: &Database) -> AppResult<Vec<ConnectionSnapshot>> {
    Ok(sqlx::query_as("SELECT id,created_at,reason,connection_count FROM connection_snapshots ORDER BY rowid DESC").fetch_all(&db.pool).await?)
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Policy {
    Skip,
    Copy,
    Replace,
}

struct Source {
    library: Library,
    revision: String,
    local: Library,
    deleted: HashSet<String>,
}

impl Source {
    async fn read(
        db: &Database,
        path: Option<&str>,
        snapshot_id: Option<&str>,
        passphrase: Option<&str>,
        sync: bool,
    ) -> AppResult<Self> {
        let bytes = match (path, snapshot_id) {
            (Some(path), None) => read_file(Path::new(path))?,
            (None, Some(id)) => sqlx::query_scalar::<_, String>(
                "SELECT payload FROM connection_snapshots WHERE id=?",
            )
            .bind(id)
            .fetch_optional(&db.pool)
            .await?
            .ok_or_else(|| AppError::NotFound("历史快照已过期，请重新选择".into()))?
            .into_bytes(),
            _ => return Err(AppError::Validation("请选择一份备份或历史快照".into())),
        };
        let mut library = decode(&bytes, passphrase, sync)?;
        library.normalize()?;
        let local = Library::collect(db, false, None).await?;
        let deleted: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM connections WHERE deleted_at IS NOT NULL ORDER BY id",
        )
        .fetch_all(&db.pool)
        .await?;
        let versions: Vec<(String, String)> =
            sqlx::query_as("SELECT id,updated_at FROM connections ORDER BY id")
                .fetch_all(&db.pool)
                .await?;
        let mut digest = Sha256::new();
        digest.update(&bytes);
        digest.update(serde_json::to_vec(&(&local, &deleted, &versions)).map_err(internal)?);
        Ok(Self {
            library,
            revision: format!("{:x}", digest.finalize()),
            local,
            deleted: deleted.into_iter().collect(),
        })
    }

    fn preview(self) -> ImportPreview {
        let active: HashSet<_> = self.local.connections.iter().map(|c| &c.id).collect();
        let mut preview = ImportPreview {
            revision: self.revision,
            names: vec![],
            conflicts: vec![],
            deleted_count: 0,
            folder_count: self.library.folders.len(),
            proxy_count: self.library.proxies.len(),
            credential_count: self
                .library
                .proxies
                .iter()
                .filter(|p| p.credential.is_some())
                .count(),
            missing_keys: 0,
            incompatible: 0,
        };
        for c in self.library.connections {
            if c.protocol == "serial" && !crate::serial::valid_device_path(&c.host) {
                preview.incompatible += 1;
                continue;
            }
            preview.missing_keys += usize::from(needs_key(&c));
            preview.credential_count += usize::from(c.credential.is_some());
            if active.contains(&c.id) || self.deleted.contains(&c.id) {
                preview.deleted_count += usize::from(self.deleted.contains(&c.id));
                preview.conflicts.push(c.name);
            } else {
                preview.names.push(c.name);
            }
        }
        preview
    }
}

pub async fn preview(
    db: &Database,
    path: Option<&str>,
    snapshot_id: Option<&str>,
    passphrase: Option<&str>,
) -> AppResult<ImportPreview> {
    Ok(Source::read(db, path, snapshot_id, passphrase, false)
        .await?
        .preview())
}

pub async fn apply(
    db: &Database,
    path: Option<&str>,
    snapshot_id: Option<&str>,
    passphrase: Option<&str>,
    revision: &str,
    policy: Policy,
) -> AppResult<ImportSummary> {
    restore(db, path, snapshot_id, passphrase, Some((revision, policy))).await
}

pub async fn sync_read(db: &Database, folder: &str, passphrase: &str) -> AppResult<SyncResult> {
    if passphrase.len() < 8 {
        return Err(AppError::Validation("同步口令至少需要 8 位".into()));
    }
    let path = Path::new(folder).join(SYNC_FILE);
    if !path.is_file() {
        return Err(AppError::NotFound(
            "同步目录中没有 CNshell-sync.cnshell.json".into(),
        ));
    }
    let path = path.to_string_lossy().into_owned();
    let summary = restore(db, Some(&path), None, Some(passphrase), None).await?;
    Ok(SyncResult {
        path,
        conflict_copy: None,
        connection_count: summary.added + summary.copied,
        encrypted: true,
        summary: Some(summary),
    })
}

fn copy_name(name: &str) -> String {
    let suffix = "（同步冲突副本）";
    let mut end = name.len().min(256 - suffix.len());
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{suffix}", &name[..end])
}

fn equivalent(
    incoming: &ExportConnection,
    existing: &ExportConnection,
    options: Option<&RdpConnectionOptions>,
    local: &Library,
    credentials: &HashMap<String, String>,
) -> bool {
    let mut c = incoming.clone();
    c.id = existing.id.clone();
    if c.private_key_path.is_none() {
        c.private_key_path = existing.private_key_path.clone();
    }
    if c.certificate_path.is_none() {
        c.certificate_path = existing.certificate_path.clone();
    }
    if let Some(secret) = c.credential.take()
        && credentials.get(&c.id) != Some(&secret)
    {
        return false;
    }
    if let Some(options) = options {
        let mut options = options.clone();
        options.connection_id = c.id.clone();
        if local.rdp.get(&c.id) != Some(&options) {
            return false;
        }
    }
    c == *existing
}

// Resolve each proxy once. Reuse an equivalent previous conflict copy, but
// never reassign a local proxy to a different target behind existing connections.
fn resolve_proxy(
    mut proxy: PortableProxy,
    local: &Library,
    ids: &HashMap<String, String>,
    active_ssh: &HashSet<String>,
    policy: Policy,
    credentials: &HashMap<String, String>,
    pending: &mut Vec<PortableProxy>,
) -> Option<String> {
    if let Some(jump) = proxy.jump_connection_id.as_mut() {
        if let Some(mapped) = ids.get(jump) {
            *jump = mapped.clone();
        }
        if !active_ssh.contains(jump) {
            return None;
        }
    }
    let same = |p: &PortableProxy| {
        p.proxy_type == proxy.proxy_type
            && p.host == proxy.host
            && p.port == proxy.port
            && p.username == proxy.username
            && p.name == proxy.name
            && p.jump_connection_id == proxy.jump_connection_id
    };
    let matches_secret = |p: &PortableProxy| {
        proxy
            .credential
            .as_ref()
            .is_none_or(|s| credentials.get(&format!("proxy:{}", p.id)) == Some(s))
    };
    if let Some(old) = local.proxies.iter().find(|p| p.id == proxy.id) {
        if same(old) && (policy == Policy::Skip || matches_secret(old)) {
            return Some(old.id.clone());
        }
        if !(same(old) && policy == Policy::Replace) {
            if let Some(copy) = local.proxies.iter().find(|p| same(p) && matches_secret(p)) {
                return Some(copy.id.clone());
            }
            proxy.id = Uuid::new_v4().to_string();
        }
    }
    let id = proxy.id.clone();
    pending.push(proxy);
    Some(id)
}

async fn restore(
    db: &Database,
    path: Option<&str>,
    snapshot_id: Option<&str>,
    passphrase: Option<&str>,
    choice: Option<(&str, Policy)>,
) -> AppResult<ImportSummary> {
    // One writer at a time, including concurrent startup syncs. Readers see
    // the last committed library while we validate and stage the entire batch.
    static IMPORT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _lock = IMPORT.lock().await;
    let mut tx = db.pool.begin_with("BEGIN IMMEDIATE").await?;
    let Source {
        mut library,
        local,
        deleted,
        revision,
    } = Source::read(db, path, snapshot_id, passphrase, choice.is_none()).await?;
    let policy = if let Some((expected, policy)) = choice {
        if revision != expected {
            return Err(AppError::Validation(
                "备份或本地连接已变化，请重新预览".into(),
            ));
        }
        policy
    } else {
        Policy::Copy
    };
    let mut summary = ImportSummary::default();
    let mut changes = Vec::new();
    let mut rows = Vec::new();
    let existing: HashMap<_, _> = local
        .connections
        .iter()
        .map(|c| (c.id.clone(), c))
        .collect();
    let local_proxies: HashSet<_> = local.proxies.iter().map(|p| p.id.clone()).collect();
    let mut known_folders: HashSet<_> = local.folders.iter().map(|f| f.id.clone()).collect();
    let mut proxies = vec![];
    let mut unresolved: BTreeMap<_, _> = library
        .proxies
        .into_iter()
        .map(|p| (p.id.clone(), p))
        .collect();
    let mut proxy_ids = HashMap::new();
    let mut ids = HashMap::new();
    let mut active_ssh: HashSet<_> = local
        .connections
        .iter()
        .filter(|c| c.protocol == "ssh")
        .map(|c| c.id.clone())
        .collect();
    let mut pending = vec![];
    let mut folders = vec![];

    for folder in &library.folders {
        if known_folders.insert(folder.id.clone()) {
            folders.push(folder);
        }
    }
    let mut keys: Vec<_> = library
        .connections
        .iter()
        .filter(|c| {
            c.credential.is_some()
                && (existing.contains_key(&c.id) || deleted.contains(&c.id))
                && policy == Policy::Copy
        })
        .flat_map(|c| {
            let name = copy_name(&c.name);
            local
                .connections
                .iter()
                .filter(move |e| e.id == c.id || e.name == name)
                .map(|e| e.id.clone())
        })
        .collect();
    if policy == Policy::Copy
        && unresolved
            .values()
            .any(|p| p.credential.is_some() && local_proxies.contains(&p.id))
    {
        keys.extend(
            local
                .proxies
                .iter()
                .filter(|p| {
                    unresolved.values().any(|new| {
                        new.credential.is_some()
                            && p.host == new.host
                            && p.port == new.port
                            && p.username == new.username
                    })
                })
                .map(|p| format!("proxy:{}", p.id)),
        );
    }
    // Only compare secrets that the local database associates with an active profile.
    // Stale entries can remain after a previous credential-free replacement.
    if !keys.is_empty() {
        let mut referenced: HashSet<String> = sqlx::query_scalar(
            "SELECT id FROM connections WHERE deleted_at IS NULL AND credential_ref IS NOT NULL",
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();
        referenced.extend(
            sqlx::query_scalar::<_, String>(
                "SELECT 'proxy:'||id FROM proxies WHERE credential_ref IS NOT NULL",
            )
            .fetch_all(&mut *tx)
            .await?,
        );
        keys.retain(|id| referenced.contains(id));
        keys.sort_unstable();
        keys.dedup();
    }
    let credentials = load_credentials(&keys)?;
    for mut c in library.connections.drain(..) {
        if c.protocol == "serial" && !crate::serial::valid_device_path(&c.host) {
            summary.incompatible += 1;
            continue;
        }
        let previous = existing.get(&c.id);
        let trashed = deleted.contains(&c.id);
        if (trashed && choice.is_none())
            || (policy == Policy::Skip && (previous.is_some() || trashed))
        {
            summary.skipped += 1;
            continue;
        }
        if let Some(proxy_id) = c.proxy_id.take() {
            if let Some(p) = unresolved.remove(&proxy_id) {
                let resolved = resolve_proxy(
                    p,
                    &local,
                    &ids,
                    &active_ssh,
                    policy,
                    &credentials,
                    &mut proxies,
                );
                proxy_ids.insert(proxy_id.clone(), resolved);
            }
            c.proxy_id = proxy_ids
                .get(&proxy_id)
                .cloned()
                .unwrap_or_else(|| local_proxies.contains(&proxy_id).then_some(proxy_id));
            if c.proxy_id.is_none() {
                summary.missing_references += 1;
            }
        }
        if c.folder_id
            .as_ref()
            .is_some_and(|id| !known_folders.contains(id))
        {
            c.folder_id = None;
            summary.missing_references += 1;
        }
        let original = c.id.clone();
        let options = library.rdp.remove(&original);
        if let Some(old) = previous
            && old.protocol == c.protocol
            && old.auth_type == c.auth_type
            && old.host == c.host
            && old.username == c.username
            && old.port == c.port
        {
            if c.private_key_path.is_none() {
                c.private_key_path = old.private_key_path.clone();
            }
            if c.certificate_path.is_none() {
                c.certificate_path = old.certificate_path.clone();
            }
        }
        if previous.is_some() || trashed {
            match policy {
                Policy::Skip => unreachable!("existing records already skipped"),
                Policy::Copy => {
                    if previous.is_some_and(|old| {
                        equivalent(&c, old, options.as_ref(), &local, &credentials)
                    }) {
                        summary.skipped += 1;
                        continue;
                    }
                    c.name = copy_name(&c.name);
                    if let Some(copy) = local.connections.iter().find(|old| {
                        old.name == c.name
                            && equivalent(&c, old, options.as_ref(), &local, &credentials)
                    }) {
                        ids.insert(original, copy.id.clone());
                        summary.skipped += 1;
                        continue;
                    }
                    c.id = Uuid::new_v4().to_string();
                    summary.copied += 1;
                }
                Policy::Replace => {
                    summary.replaced += 1;
                }
            }
        } else {
            summary.added += 1;
        }
        if c.protocol == "ssh" {
            active_ssh.insert(c.id.clone());
        } else {
            active_ssh.remove(&c.id);
        }
        ids.insert(original, c.id.clone());
        pending.push((c, options));
    }

    for p in unresolved.into_values() {
        if policy == Policy::Skip && local_proxies.contains(&p.id) {
            continue;
        }
        resolve_proxy(
            p,
            &local,
            &ids,
            &active_ssh,
            policy,
            &credentials,
            &mut proxies,
        );
    }
    if pending.is_empty() && folders.is_empty() && proxies.is_empty() {
        return Ok(summary);
    }
    snapshot_in(&mut tx, &local, "导入前").await?;
    // Folders can arrive child-first. An SSH jump proxy references a connection,
    // which can itself reference another proxy. Check all FKs at commit.
    sqlx::query("PRAGMA defer_foreign_keys = ON")
        .execute(&mut *tx)
        .await?;
    for f in folders {
        let parent = f
            .parent_id
            .as_ref()
            .filter(|id| known_folders.contains(*id));
        sqlx::query("INSERT INTO folders(id,name,parent_id,sort_order)VALUES(?,?,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name,parent_id=excluded.parent_id,sort_order=excluded.sort_order,deleted_at=NULL WHERE folders.deleted_at IS NOT NULL")
            .bind(&f.id).bind(&f.name).bind(parent).bind(f.sort_order).execute(&mut *tx).await?;
    }
    for mut p in proxies {
        let key = format!("proxy:{}", p.id);
        let reference = p.credential.take().map(|value| {
            changes.push((key.clone(), Some(value)));
            credential_ref(&key)
        });
        let now = Utc::now().to_rfc3339();
        sqlx::query("INSERT INTO proxies(id,name,type,host,port,username,credential_ref,jump_connection_id,created_at,updated_at)VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET credential_ref=excluded.credential_ref,updated_at=excluded.updated_at")
            .bind(p.id).bind(p.name).bind(p.proxy_type).bind(p.host).bind(p.port).bind(p.username).bind(reference).bind(p.jump_connection_id).bind(&now).bind(&now).execute(&mut *tx).await?;
    }
    for (mut c, options) in pending {
        if c.protocol == "rdp"
            && let Some(mut options) = options
        {
            options.connection_id = c.id.clone();
            if let Some(current) = db
                .load_named_state::<RdpConnectionOptions>(&format!("cnshell.rdp.{}", c.id))
                .await?
            {
                options.drive_path = current.drive_path;
                options.display_id = current.display_id;
            }
            sqlx::query("INSERT INTO workspace_state(key,value,updated_at)VALUES(?,?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at")
                .bind(format!("cnshell.rdp.{}",c.id)).bind(serde_json::to_string(&options).map_err(internal)?).bind(Utc::now().to_rfc3339()).execute(&mut *tx).await?;
        }
        summary.missing_keys += usize::from(needs_key(&c));
        let reference = c.credential.take().map(|value| {
            changes.push((c.id.clone(), Some(value)));
            credential_ref(&c.id)
        });
        rows.push((c.into_input(), reference));
    }
    Database::import_connections(&mut tx, &rows).await?;
    // Count after the upsert, which retains a password only for the same identity.
    for (item, reference) in &rows {
        if reference.is_none()
            && (item.protocol == "rdp" || item.protocol == "ssh" && item.auth_type == "password")
        {
            let missing: bool =
                sqlx::query_scalar("SELECT credential_ref IS NULL FROM connections WHERE id=?")
                    .bind(&item.id)
                    .fetch_one(&mut *tx)
                    .await?;
            summary.missing_passwords += usize::from(missing);
        }
    }
    let undo = change_credentials(&changes)?;
    if let Err(error) = tx.commit().await {
        change_credentials(&undo)?;
        return Err(error.into());
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    thread_local! {
        static VAULT: RefCell<HashMap<String, String>> = RefCell::default();
        static FAIL_WRITE: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
    }
    pub(super) fn load_credentials(ids: &[String]) -> AppResult<HashMap<String, String>> {
        Ok(VAULT.with_borrow(|v| {
            ids.iter()
                .filter_map(|k| v.get(k).map(|s| (k.clone(), s.clone())))
                .collect()
        }))
    }
    pub(super) fn change_credentials(
        changes: &crate::ssh::CredentialChanges,
    ) -> AppResult<crate::ssh::CredentialChanges> {
        if FAIL_WRITE.replace(false) {
            return Err(AppError::Storage("test write failure".into()));
        }
        Ok(VAULT.with_borrow_mut(|v| {
            changes
                .iter()
                .map(|(id, value)| {
                    let previous = if let Some(value) = value {
                        v.insert(id.clone(), value.clone())
                    } else {
                        v.remove(id)
                    };
                    (id.clone(), previous)
                })
                .collect()
        }))
    }
    async fn import(db: &Database, path: &str, passphrase: Option<&str>) -> AppResult<usize> {
        let plan = preview(db, Some(path), None, passphrase).await?;
        Ok(apply(
            db,
            Some(path),
            None,
            passphrase,
            &plan.revision,
            Policy::Skip,
        )
        .await?
        .added)
    }
    #[test]
    fn derived_keys_are_stable_and_salt_specific() {
        let a = derive_key("long-password", b"0123456789abcdef").unwrap();
        let b = derive_key("long-password", b"0123456789abcdef").unwrap();
        let c = derive_key("long-password", b"fedcba9876543210").unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
    #[tokio::test]
    async fn encrypted_backup_round_trip_and_wrong_passphrase_rejection() {
        let directory = tempfile::tempdir().unwrap();
        let source = Database::open(&directory.path().join("source.sqlite"))
            .await
            .unwrap();
        let input = SaveConnectionInput {
            id: "backup-roundtrip".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Backup Server".into(),
            host: "backup.example".into(),
            port: 2222,
            username: "operator".into(),
            auth_type: "sshAgent".into(),
            private_key_path: None,
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: "encrypted".into(),
            tags: vec!["production".into()],
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: Default::default(),
            credential: None,
        };
        source.save_connection(&input, None).await.unwrap();
        let path = directory.path().join("connections.json");
        export(
            &source,
            path.to_str().unwrap(),
            true,
            Some("correct horse battery staple"),
        )
        .await
        .unwrap();
        let serialized = std::fs::read_to_string(&path).unwrap();
        assert!(serialized.contains("argon2id+aes-256-gcm"));
        assert!(!serialized.contains("backup.example"));
        let target = Database::open(&directory.path().join("target.sqlite"))
            .await
            .unwrap();
        assert!(matches!(
            import(&target, path.to_str().unwrap(), Some("wrong passphrase")).await,
            Err(AppError::Authentication(_))
        ));
        assert_eq!(
            import(
                &target,
                path.to_str().unwrap(),
                Some("correct horse battery staple")
            )
            .await
            .unwrap(),
            1
        );
        let restored = target.get_connection("backup-roundtrip").await.unwrap();
        assert_eq!(restored.host, "backup.example");
        assert_eq!(restored.tags, vec!["production"]);
    }
    #[tokio::test]
    async fn serial_options_survive_export_import_and_encrypted_sync() {
        let directory = tempfile::tempdir().unwrap();
        let source = Database::open(&directory.path().join("serial-source.sqlite"))
            .await
            .unwrap();
        let options = crate::models::SerialConnectionOptions {
            connection_id: "serial-backup".into(),
            data_bits: 7,
            parity: "odd".into(),
            stop_bits: 2,
            flow_control: "hardware".into(),
            dtr: false,
            rts: true,
        };
        let input = SaveConnectionInput {
            id: options.connection_id.clone(),
            folder_id: None,
            protocol: "serial".into(),
            name: "Console cable".into(),
            host: if cfg!(target_os = "windows") {
                "COM7"
            } else {
                "/dev/cu.usbserial-test"
            }
            .into(),
            port: 115_200,
            username: "serial".into(),
            auth_type: "none".into(),
            private_key_path: None,
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: String::new(),
            tags: vec![],
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: crate::serial::environment_with_options(&Default::default(), &options)
                .unwrap(),
            credential: None,
        };
        source.save_connection(&input, None).await.unwrap();

        let export_path = directory.path().join("serial.json");
        export_one(&source, &input.id, export_path.to_str().unwrap())
            .await
            .unwrap();
        let imported = Database::open(&directory.path().join("serial-import.sqlite"))
            .await
            .unwrap();
        import(&imported, export_path.to_str().unwrap(), None)
            .await
            .unwrap();
        assert_eq!(
            crate::serial::options_from_profile(&imported.get_connection(&input.id).await.unwrap())
                .unwrap(),
            options
        );

        let sync_folder = directory.path().join("sync");
        std::fs::create_dir(&sync_folder).unwrap();
        sync_write(
            &source,
            sync_folder.to_str().unwrap(),
            "serial-sync-password",
            &SyncOptions {
                include_hosts: true,
                include_private_key_paths: false,
                include_credentials: false,
            },
        )
        .await
        .unwrap();
        let synced = Database::open(&directory.path().join("serial-sync.sqlite"))
            .await
            .unwrap();
        sync_read(
            &synced,
            sync_folder.to_str().unwrap(),
            "serial-sync-password",
        )
        .await
        .unwrap();
        assert_eq!(
            crate::serial::options_from_profile(&synced.get_connection(&input.id).await.unwrap())
                .unwrap(),
            options
        );
    }
    #[tokio::test]
    async fn encrypted_sync_hides_hosts_preserves_versions_and_import_conflicts() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("sync.sqlite"))
            .await
            .unwrap();
        let input = SaveConnectionInput {
            id: "same-id".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Local".into(),
            host: "secret-host.example".into(),
            port: 22,
            username: "root".into(),
            auth_type: "sshAgent".into(),
            private_key_path: Some("/secret/key".into()),
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: "".into(),
            tags: vec![],
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: Default::default(),
            credential: None,
        };
        db.save_connection(&input, None).await.unwrap();
        let options = SyncOptions {
            include_hosts: true,
            include_private_key_paths: false,
            include_credentials: false,
        };
        let first = sync_write(
            &db,
            directory.path().to_str().unwrap(),
            "sync-password",
            &options,
        )
        .await
        .unwrap();
        let serialized = std::fs::read_to_string(&first.path).unwrap();
        assert!(!serialized.contains("secret-host.example"));
        assert!(!serialized.contains("/secret/key"));
        let second = sync_write(
            &db,
            directory.path().to_str().unwrap(),
            "sync-password",
            &options,
        )
        .await
        .unwrap();
        assert!(second.conflict_copy.is_none());
        let result = sync_read(&db, directory.path().to_str().unwrap(), "sync-password")
            .await
            .unwrap();
        assert_eq!(result.connection_count, 0);
        assert_eq!(db.list_connections().await.unwrap().len(), 1);
        let mut changed = input;
        changed.name = "Edited".into();
        db.save_connection(&changed, None).await.unwrap();
        for _ in 0..2 {
            sync_read(&db, directory.path().to_str().unwrap(), "sync-password")
                .await
                .unwrap();
        }
        let all = db.list_connections().await.unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|c| c.name.contains("冲突副本")));
        assert_eq!(db.get_connection("same-id").await.unwrap().name, "Edited");
    }
    #[tokio::test]
    async fn single_connection_export_uses_importable_secret_free_envelope() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("single.sqlite"))
            .await
            .unwrap();
        for (id, host) in [("one", "one.example"), ("two", "two.example")] {
            let input = SaveConnectionInput {
                id: id.into(),
                folder_id: None,
                protocol: "ssh".into(),
                name: id.into(),
                host: host.into(),
                port: 22,
                username: "root".into(),
                auth_type: "sshAgent".into(),
                private_key_path: None,
                certificate_path: None,
                host_key_policy: "strict".into(),
                note: "".into(),
                tags: vec![],
                encoding: "UTF-8".into(),
                startup_command: None,
                proxy_id: None,
                environment: Default::default(),
                credential: None,
            };
            db.save_connection(&input, None).await.unwrap();
        }
        let path = directory.path().join("one.json");
        export_one(&db, "one", path.to_str().unwrap())
            .await
            .unwrap();
        let serialized = std::fs::read_to_string(&path).unwrap();
        assert!(serialized.contains("one.example"));
        assert!(!serialized.contains("two.example"));
        let imported = Database::open(&directory.path().join("imported.sqlite"))
            .await
            .unwrap();
        assert_eq!(
            import(&imported, path.to_str().unwrap(), None)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            imported.get_connection("one").await.unwrap().host,
            "one.example"
        );
    }
    #[tokio::test]
    async fn import_drops_references_missing_on_the_target_mac() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("portable.json");
        let connection = ExportConnection {
            id: "portable".into(),
            folder_id: Some("other-mac-folder".into()),
            protocol: "ssh".into(),
            name: "Portable".into(),
            host: "portable.example".into(),
            port: 22,
            username: "root".into(),
            auth_type: "sshAgent".into(),
            private_key_path: None,
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: "".into(),
            tags: vec![],
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: Some("other-mac-proxy".into()),
            environment: Default::default(),
            credential: None,
        };
        std::fs::write(
            &path,
            serde_json::to_vec(&BackupEnvelope::Plain {
                version: 1,
                library: Library {
                    connections: vec![connection],
                    ..Default::default()
                },
            })
            .unwrap(),
        )
        .unwrap();
        let db = Database::open(&directory.path().join("target.sqlite"))
            .await
            .unwrap();
        assert_eq!(import(&db, path.to_str().unwrap(), None).await.unwrap(), 1);
        let imported = db.get_connection("portable").await.unwrap();
        assert!(imported.folder_id.is_none());
        assert!(imported.proxy_id.is_none());
    }
    #[tokio::test]
    async fn plain_backup_cannot_smuggle_credentials_into_keychain() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("unsafe.json");
        let connection = ExportConnection {
            id: "unsafe".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Unsafe".into(),
            host: "unsafe.example".into(),
            port: 22,
            username: "root".into(),
            auth_type: "password".into(),
            private_key_path: None,
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: "".into(),
            tags: vec![],
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: Default::default(),
            credential: Some("must-not-import".into()),
        };
        std::fs::write(
            &path,
            serde_json::to_vec(&BackupEnvelope::Plain {
                version: 1,
                library: Library {
                    connections: vec![connection],
                    ..Default::default()
                },
            })
            .unwrap(),
        )
        .unwrap();
        let db = Database::open(&directory.path().join("unsafe.sqlite"))
            .await
            .unwrap();
        assert!(matches!(
            import(&db, path.to_str().unwrap(), None).await,
            Err(AppError::Validation(_))
        ));
        assert!(db.list_connections().await.unwrap().is_empty());
    }
    #[tokio::test]
    async fn oversized_backup_is_rejected_before_reading_contents() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("huge.json");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(50 * 1024 * 1024 + 1).unwrap();
        let db = Database::open(&directory.path().join("huge.sqlite"))
            .await
            .unwrap();
        assert!(matches!(
            import(&db, path.to_str().unwrap(), None).await,
            Err(AppError::Validation(_))
        ));
    }

    fn example(id: &str, protocol: &str, auth: &str) -> SaveConnectionInput {
        SaveConnectionInput {
            id: id.into(),
            folder_id: None,
            protocol: protocol.into(),
            name: id.into(),
            host: "demo.example".into(),
            port: if protocol == "rdp" { 3389 } else { 22 },
            username: "user".into(),
            auth_type: auth.into(),
            private_key_path: matches!(auth, "privateKey" | "sshCertificate")
                .then(|| "/example/not-shared.key".into()),
            certificate_path: (auth == "sshCertificate").then(|| "/example/not-shared.crt".into()),
            host_key_policy: "strict".into(),
            note: String::new(),
            tags: vec![],
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: Default::default(),
            credential: None,
        }
    }

    #[tokio::test]
    async fn encrypted_migration_preserves_rdp_ssh_jump_credentials_and_nested_folders() {
        let d = tempfile::tempdir().unwrap();
        let a = Database::open(&d.path().join("from.sqlite")).await.unwrap();
        let b = Database::open(&d.path().join("to.sqlite")).await.unwrap();
        a.save_folder("root", "Parent", None).await.unwrap();
        a.save_folder("child", "Child", Some("root")).await.unwrap();
        let mut rdp = example("desktop", "rdp", "password");
        rdp.folder_id = Some("child".into());
        let mut settings = crate::rdp::default_options(rdp.id.clone());
        settings.quality = "balanced".into();
        settings.display_id = Some(2);
        settings.drive_path = Some("/local-only".into());
        a.save_named_state(
            "cnshell.rdp.desktop",
            &serde_json::to_value(settings).unwrap(),
        )
        .await
        .unwrap();
        a.save_connection(&rdp, Some("saved")).await.unwrap();
        a.save_connection(&example("entry", "ssh", "password"), Some("saved"))
            .await
            .unwrap();
        let mut p = SaveProxyInput {
            id: "hop".into(),
            name: "Hop".into(),
            proxy_type: "sshJump".into(),
            host: String::new(),
            port: 22,
            username: None,
            jump_connection_id: Some("entry".into()),
            credential: None,
        };
        a.save_proxy(&p, None).await.unwrap();
        p.id = "http".into();
        p.proxy_type = "http".into();
        p.host = "test.invalid".into();
        p.username = Some("demo".into());
        p.jump_connection_id = None;
        a.save_proxy(&p, Some("saved")).await.unwrap();
        let mut target = example("destination", "ssh", "sshAgent");
        target.proxy_id = Some("hop".into());
        a.save_connection(&target, None).await.unwrap();
        let values = vec![
            ("entry".to_owned(), Some("fake-ssh".into())),
            ("desktop".into(), Some("fake-rdp".into())),
            ("proxy:http".into(), Some("fake-proxy".into())),
        ];
        change_credentials(&values).unwrap();
        let f = d.path().join("backup.json");
        let path = f.to_str().unwrap();
        export(&a, path, true, Some("test-pass")).await.unwrap();
        VAULT.with_borrow_mut(|m| m.clear());
        let preview = preview(&b, Some(path), None, Some("test-pass"))
            .await
            .unwrap();
        assert_eq!(preview.credential_count, 3);
        assert!(b.list_connections().await.unwrap().is_empty());
        assert_eq!(import(&b, path, Some("test-pass")).await.unwrap(), 3);
        for (key, secret) in values {
            assert_eq!(VAULT.with_borrow(|m| m.get(&key).cloned()), secret);
        }
        let restored = b.get_connection("desktop").await.unwrap();
        assert!(restored.has_credential);
        assert_eq!(restored.folder_id.as_deref(), Some("child"));
        assert_eq!(b.folders().await.unwrap().len(), 2);
        assert_eq!(
            b.get_connection("destination")
                .await
                .unwrap()
                .proxy_id
                .as_deref(),
            Some("hop")
        );
        assert_eq!(
            b.get_proxy("hop")
                .await
                .unwrap()
                .jump_connection_id
                .as_deref(),
            Some("entry")
        );
        let result = b
            .load_named_state::<RdpConnectionOptions>("cnshell.rdp.desktop")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result.quality, "balanced");
        assert!(result.drive_path.is_none() && result.display_id.is_none());
        snapshot(&b, "check").await.unwrap();
        let payload: String = sqlx::query_scalar("SELECT payload FROM connection_snapshots")
            .fetch_one(&b.pool)
            .await
            .unwrap();
        assert!(!payload.contains("fake-"));
    }

    #[tokio::test]
    async fn missing_key_and_certificate_do_not_block_other_hosts_or_empty_writes() {
        let d = tempfile::tempdir().unwrap();
        let a = Database::open(&d.path().join("from.sqlite")).await.unwrap();
        let b = Database::open(&d.path().join("to.sqlite")).await.unwrap();
        for auth in ["password", "privateKey", "sshCertificate"] {
            a.save_connection(&example(auth, "ssh", auth), None)
                .await
                .unwrap();
        }
        let path = d.path().to_str().unwrap();
        let options = SyncOptions {
            include_hosts: true,
            ..Default::default()
        };
        sync_write(&a, path, "test-pass", &options).await.unwrap();
        let file = d.path().join(SYNC_FILE);
        let original = std::fs::read(&file).unwrap();
        assert!(
            sync_write(&a, path, "test-pass", &SyncOptions::default())
                .await
                .is_err()
        );
        assert!(sync_write(&b, path, "test-pass", &options).await.is_err());
        assert_eq!(std::fs::read(&file).unwrap(), original);
        let result = sync_read(&b, path, "test-pass").await.unwrap();
        assert_eq!(result.connection_count, 3);
        assert_eq!(result.summary.unwrap().missing_keys, 2);
        assert!(
            b.get_connection("privateKey")
                .await
                .unwrap()
                .private_key_path
                .is_none()
        );
        assert_eq!(
            sync_read(&b, path, "test-pass")
                .await
                .unwrap()
                .connection_count,
            0
        );
        let mut fixed = example("privateKey", "ssh", "privateKey");
        fixed.private_key_path = Some("/replacement".into());
        b.save_connection(&fixed, None).await.unwrap();
        assert_eq!(
            sync_read(&b, path, "test-pass")
                .await
                .unwrap()
                .connection_count,
            0
        );
        assert_eq!(
            b.get_connection("privateKey")
                .await
                .unwrap()
                .private_key_path,
            fixed.private_key_path
        );
    }

    #[tokio::test]
    async fn conflicts_require_a_current_preview_and_snapshot_can_restore_the_local_version() {
        let d = tempfile::tempdir().unwrap();
        let db = Database::open(&d.path().join("restore.sqlite"))
            .await
            .unwrap();
        let f = d.path().join("backup.json");
        let path = f.to_str().unwrap();
        let mut row = example("id", "ssh", "password");
        db.save_connection(&row, None).await.unwrap();
        export(&db, path, false, None).await.unwrap();
        let stale = preview(&db, Some(path), None, None).await.unwrap();
        row.name = "new".into();
        db.save_connection(&row, None).await.unwrap();
        assert!(
            apply(
                &db,
                Some(path),
                None,
                None,
                &stale.revision,
                Policy::Replace
            )
            .await
            .is_err()
        );
        let now = preview(&db, Some(path), None, None).await.unwrap();
        assert_eq!(
            apply(&db, Some(path), None, None, &now.revision, Policy::Skip)
                .await
                .unwrap()
                .skipped,
            1
        );
        assert_eq!(db.get_connection("id").await.unwrap().name, "new");
        apply(&db, Some(path), None, None, &now.revision, Policy::Replace)
            .await
            .unwrap();
        assert_eq!(db.get_connection("id").await.unwrap().name, "id");
        let snap = history(&db).await.unwrap().remove(0);
        let view = preview(&db, None, Some(&snap.id), None).await.unwrap();
        apply(
            &db,
            None,
            Some(&snap.id),
            None,
            &view.revision,
            Policy::Replace,
        )
        .await
        .unwrap();
        assert_eq!(db.get_connection("id").await.unwrap().name, "new");
        db.delete_connection("id").await.unwrap();
        let view = preview(&db, Some(path), None, None).await.unwrap();
        assert_eq!(view.deleted_count, 1);
        assert_eq!(import(&db, path, None).await.unwrap(), 0);
        assert_eq!(db.deleted_connections().await.unwrap().len(), 1);
        apply(&db, Some(path), None, None, &view.revision, Policy::Copy)
            .await
            .unwrap();
        assert_eq!(db.deleted_connections().await.unwrap().len(), 1);
        assert_eq!(db.list_connections().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn legacy_encrypted_array_is_still_importable_and_plain_proxy_secrets_are_rejected() {
        let d = tempfile::tempdir().unwrap();
        let db = Database::open(&d.path().join("legacy.sqlite"))
            .await
            .unwrap();
        let path = d.path().join("file.json");
        let input = example("legacy", "ssh", "password");
        let profile = db.save_connection(&input, None).await.unwrap();
        let clear = serde_json::to_vec(&vec![ExportConnection::from_profile(
            profile,
            Some("mock".into()),
        )])
        .unwrap();
        let salt = [7u8; 16];
        let nonce = [9u8; 12];
        let pass = "legacy-phrase";
        let cipher = Aes256Gcm::new_from_slice(&derive_key(pass, &salt).unwrap()).unwrap();
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce), clear.as_slice())
            .unwrap();
        let envelope = BackupEnvelope::Encrypted {
            version: 1,
            kdf: "argon2id+aes-256-gcm".into(),
            salt: STANDARD.encode(salt),
            nonce: STANDARD.encode(nonce),
            ciphertext: STANDARD.encode(ciphertext),
        };
        std::fs::write(&path, serde_json::to_vec(&envelope).unwrap()).unwrap();
        let target = Database::open(&d.path().join("empty.sqlite"))
            .await
            .unwrap();
        assert_eq!(
            import(&target, path.to_str().unwrap(), Some(pass))
                .await
                .unwrap(),
            1
        );
        assert!(
            target
                .get_connection("legacy")
                .await
                .unwrap()
                .has_credential
        );
        let plain=br#"{"format":"plain","version":1,"connections":[],"proxies":[{"id":"p","type":"http","name":"demo","host":"x","port":80,"credential":"fake"}]}"#;
        assert!(decode(plain, None, false).is_err());
    }
    #[tokio::test]
    async fn resync_keeps_changed_jump_route_and_does_not_duplicate_proxies() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("routes.sqlite"))
            .await
            .unwrap();
        let mut jump = example("z-jump", "ssh", "sshAgent");
        db.save_connection(&jump, None).await.unwrap();
        db.save_proxy(
            &SaveProxyInput {
                id: "hop".into(),
                name: "Jump".into(),
                proxy_type: "sshJump".into(),
                host: String::new(),
                port: 22,
                username: None,
                jump_connection_id: Some("z-jump".into()),
                credential: None,
            },
            None,
        )
        .await
        .unwrap();
        let mut target = example("a-target", "ssh", "sshAgent");
        target.proxy_id = Some("hop".into());
        db.save_connection(&target, None).await.unwrap();
        let folder = dir.path().to_str().unwrap();
        sync_write(
            &db,
            folder,
            "test-pass",
            &SyncOptions {
                include_hosts: true,
                include_private_key_paths: false,
                include_credentials: false,
            },
        )
        .await
        .unwrap();
        jump.host = "edited.example".into();
        db.save_connection(&jump, None).await.unwrap();
        for expected in [2, 0] {
            let result = sync_read(&db, folder, "test-pass").await.unwrap();
            assert_eq!(result.connection_count, expected);
            assert_eq!(db.proxies().await.unwrap().len(), 2);
            assert_eq!(db.list_connections().await.unwrap().len(), 4);
        }
        let copy = db
            .list_connections()
            .await
            .unwrap()
            .into_iter()
            .find(|c| c.name == copy_name("a-target"))
            .unwrap();
        let route = db
            .get_proxy(copy.proxy_id.as_deref().unwrap())
            .await
            .unwrap();
        let host = db
            .get_connection(route.jump_connection_id.as_deref().unwrap())
            .await
            .unwrap();
        assert_eq!(host.host, "demo.example");
        assert_eq!(
            db.get_connection("z-jump").await.unwrap().host,
            "edited.example"
        );
    }

    #[tokio::test]
    async fn credential_failure_rolls_back_the_entire_import_and_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let a = Database::open(&dir.path().join("a.sqlite")).await.unwrap();
        let b = Database::open(&dir.path().join("b.sqlite")).await.unwrap();
        b.save_connection(&example("local", "ssh", "sshAgent"), None)
            .await
            .unwrap();
        a.save_folder("test", "test", None).await.unwrap();
        a.save_connection(&example("saved", "ssh", "password"), Some("saved"))
            .await
            .unwrap();
        let file = dir.path().join("backup.json");
        let path = file.to_str().unwrap();
        VAULT.with_borrow_mut(|v| v.clear());
        assert!(export(&a, path, true, Some("test-pass")).await.is_err());
        assert!(!file.exists());
        change_credentials(&vec![("saved".into(), Some("dummy".into()))]).unwrap();
        export(&a, path, true, Some("test-pass")).await.unwrap();
        VAULT.with_borrow_mut(|v| v.clear());
        FAIL_WRITE.set(true);
        assert!(matches!(
            import(&b, path, Some("test-pass")).await,
            Err(AppError::Storage(_))
        ));
        assert_eq!(b.list_connections().await.unwrap().len(), 1);
        assert!(b.folders().await.unwrap().is_empty());
        assert!(history(&b).await.unwrap().is_empty());
        assert!(VAULT.with_borrow(|v| v.is_empty()));
    }

    #[tokio::test]
    async fn history_deduplicates_and_retains_ten_recent_configurations() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("history.sqlite"))
            .await
            .unwrap();
        let mut item = example("test", "ssh", "sshAgent");
        for i in 0..12 {
            item.note = i.to_string();
            db.save_connection(&item, None).await.unwrap();
            snapshot(&db, &item.note).await.unwrap();
            snapshot(&db, "duplicate").await.unwrap();
        }
        let items = history(&db).await.unwrap();
        assert_eq!(items.len(), 10);
        assert_eq!(items[0].reason, "11");
        assert_eq!(items[9].reason, "2");
    }

    #[tokio::test]
    async fn plain_replacement_only_reuses_password_for_same_host_and_account() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("reuse.sqlite"))
            .await
            .unwrap();
        let mut item = example("id", "ssh", "password");
        db.save_connection(&item, Some("existing")).await.unwrap();
        let file = dir.path().join("old.json");
        let path = file.to_str().unwrap();
        export(&db, path, false, None).await.unwrap();
        for (host, expected_missing) in [("demo.example", 0), ("changed.example", 1)] {
            item.host = host.into();
            db.save_connection(&item, Some("existing")).await.unwrap();
            let view = preview(&db, Some(path), None, None).await.unwrap();
            let summary = apply(&db, Some(path), None, None, &view.revision, Policy::Replace)
                .await
                .unwrap();
            assert_eq!(summary.missing_passwords, expected_missing);
            assert_eq!(
                db.get_connection("id").await.unwrap().has_credential,
                expected_missing == 0
            );
        }
    }
}
