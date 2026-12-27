use crate::{
    error::{AppError, AppResult},
    models::*,
};
use chrono::Utc;
use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow},
};
use std::{path::Path, str::FromStr, time::Duration};

#[derive(Clone)]
pub struct Database {
    pub pool: SqlitePool,
}

impl Database {
    pub async fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        backup_database_files(path)?;
        let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))?
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal);
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await?;
        // Public releases keep migrations additive so an older app can reopen a database
        // after an updater rollback while still validating every migration it knows.
        let mut migrations = include!(concat!(env!("OUT_DIR"), "/migrations.rs"));
        migrations.set_ignore_missing(true);
        migrations
            .run(&pool)
            .await
            .map_err(|error| AppError::Storage(error.to_string()))?;
        sqlx::query("UPDATE transfer_tasks SET status='failed', error='应用上次退出时传输未完成，请确认后重试' WHERE status IN ('queued','running','paused')")
            .execute(&pool).await?;
        Ok(Self { pool })
    }

    pub async fn list_connections(&self) -> AppResult<Vec<ConnectionProfile>> {
        let rows = sqlx::query("SELECT id, folder_id, protocol, name, host, port, username, auth_type, private_key_path, certificate_path, host_key_policy, note, tags, encoding, startup_command, proxy_id, environment, credential_ref, created_at, updated_at, last_connected_at FROM connections WHERE deleted_at IS NULL ORDER BY name COLLATE NOCASE")
            .fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(connection_from_row).collect())
    }

    pub async fn deleted_connections(&self) -> AppResult<Vec<ConnectionProfile>> {
        let rows=sqlx::query("SELECT id, folder_id, protocol, name, host, port, username, auth_type, private_key_path, certificate_path, host_key_policy, note, tags, encoding, startup_command, proxy_id, environment, credential_ref, created_at, deleted_at AS updated_at, last_connected_at FROM connections WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC").fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(connection_from_row).collect())
    }

    pub async fn get_connection(&self, id: &str) -> AppResult<ConnectionProfile> {
        sqlx::query("SELECT id, folder_id, protocol, name, host, port, username, auth_type, private_key_path, certificate_path, host_key_policy, note, tags, encoding, startup_command, proxy_id, environment, credential_ref, created_at, updated_at, last_connected_at FROM connections WHERE id = ? AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?
            .map(connection_from_row)
            .ok_or_else(|| AppError::NotFound(id.into()))
    }

    pub async fn connection_id_exists(&self, id: &str) -> AppResult<bool> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM connections WHERE id = ?")
            .bind(id)
            .fetch_one(&self.pool)
            .await?;
        Ok(count > 0)
    }

    pub async fn import_connections(
        transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        inputs: &[(SaveConnectionInput, Option<String>)],
    ) -> AppResult<()> {
        for (input, credential_ref) in inputs {
            let now = Utc::now().to_rfc3339();
            let existing =
                sqlx::query_scalar::<_, String>("SELECT created_at FROM connections WHERE id=?")
                    .bind(&input.id)
                    .fetch_optional(&mut **transaction)
                    .await?;
            let created = existing.unwrap_or_else(|| now.clone());
            sqlx::query("INSERT INTO connections (id,folder_id,protocol,name,host,port,username,auth_type,credential_ref,private_key_path,certificate_path,host_key_policy,note,tags,encoding,startup_command,proxy_id,environment,created_at,updated_at,deleted_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,NULL) ON CONFLICT(id) DO UPDATE SET folder_id=excluded.folder_id,protocol=excluded.protocol,name=excluded.name,host=excluded.host,port=excluded.port,username=excluded.username,auth_type=excluded.auth_type,credential_ref=CASE WHEN excluded.protocol='ssh' AND excluded.auth_type IN ('sshAgent','fido2Agent') THEN NULL WHEN connections.auth_type!=excluded.auth_type OR connections.protocol!=excluded.protocol OR connections.host!=excluded.host OR connections.port!=excluded.port OR connections.username!=excluded.username THEN excluded.credential_ref ELSE COALESCE(excluded.credential_ref,connections.credential_ref) END,private_key_path=excluded.private_key_path,certificate_path=excluded.certificate_path,host_key_policy=excluded.host_key_policy,note=excluded.note,tags=excluded.tags,encoding=excluded.encoding,startup_command=excluded.startup_command,proxy_id=excluded.proxy_id,environment=excluded.environment,updated_at=excluded.updated_at,deleted_at=NULL")
                .bind(&input.id).bind(&input.folder_id).bind(&input.protocol).bind(&input.name).bind(&input.host).bind(input.port).bind(&input.username).bind(&input.auth_type).bind(credential_ref).bind(&input.private_key_path).bind(&input.certificate_path).bind(&input.host_key_policy).bind(&input.note).bind(serde_json::to_string(&input.tags).unwrap_or_else(|_|"[]".into())).bind(&input.encoding).bind(&input.startup_command).bind(&input.proxy_id).bind(serde_json::to_string(&input.environment).unwrap_or_else(|_|"{}".into())).bind(&created).bind(&now).execute(&mut **transaction).await?;
        }
        Ok(())
    }

    pub async fn set_connection_credential_ref(
        &self,
        id: &str,
        credential_ref: &str,
    ) -> AppResult<ConnectionProfile> {
        let affected = sqlx::query("UPDATE connections SET credential_ref=?,updated_at=? WHERE id=? AND deleted_at IS NULL")
            .bind(credential_ref)
            .bind(Utc::now().to_rfc3339())
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        if affected == 0 {
            return Err(AppError::NotFound(id.into()));
        }
        self.get_connection(id).await
    }

    pub async fn set_connection_environment(
        &self,
        id: &str,
        environment: &std::collections::BTreeMap<String, String>,
    ) -> AppResult<ConnectionProfile> {
        validate_environment(environment)?;
        let serialized = serde_json::to_string(environment)
            .map_err(|error| AppError::Internal(error.to_string()))?;
        let affected = sqlx::query(
            "UPDATE connections SET environment=?,updated_at=? WHERE id=? AND deleted_at IS NULL",
        )
        .bind(serialized)
        .bind(Utc::now().to_rfc3339())
        .bind(id)
        .execute(&self.pool)
        .await?
        .rows_affected();
        if affected == 0 {
            return Err(AppError::NotFound(id.into()));
        }
        self.get_connection(id).await
    }

    pub async fn remove_inserted_connection(&self, id: &str) -> AppResult<()> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query("DELETE FROM workspace_state WHERE key IN (?,?,?)")
            .bind(format!("cnshell.protocol.{id}"))
            .bind(format!("cnshell.rdp.{id}"))
            .bind(format!("cnshell.serial.{id}"))
            .execute(&mut *transaction)
            .await?;
        sqlx::query("DELETE FROM connections WHERE id=?")
            .bind(id)
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    pub async fn save_connection(
        &self,
        input: &SaveConnectionInput,
        credential_ref: Option<&str>,
    ) -> AppResult<ConnectionProfile> {
        validate_connection(input)?;
        let now = Utc::now().to_rfc3339();
        let existing =
            sqlx::query_scalar::<_, String>("SELECT created_at FROM connections WHERE id = ?")
                .bind(&input.id)
                .fetch_optional(&self.pool)
                .await?;
        let created = existing.unwrap_or_else(|| now.clone());
        sqlx::query("INSERT INTO connections (id,folder_id,protocol,name,host,port,username,auth_type,credential_ref,private_key_path,certificate_path,host_key_policy,note,tags,encoding,startup_command,proxy_id,environment,created_at,updated_at,deleted_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,NULL) ON CONFLICT(id) DO UPDATE SET folder_id=excluded.folder_id,protocol=excluded.protocol,name=excluded.name,host=excluded.host,port=excluded.port,username=excluded.username,auth_type=excluded.auth_type,credential_ref=CASE WHEN excluded.protocol='ssh' AND excluded.auth_type IN ('sshAgent','fido2Agent') THEN NULL WHEN connections.auth_type!=excluded.auth_type THEN excluded.credential_ref ELSE COALESCE(excluded.credential_ref,connections.credential_ref) END,private_key_path=excluded.private_key_path,certificate_path=excluded.certificate_path,host_key_policy=excluded.host_key_policy,note=excluded.note,tags=excluded.tags,encoding=excluded.encoding,startup_command=excluded.startup_command,proxy_id=excluded.proxy_id,environment=excluded.environment,updated_at=excluded.updated_at,deleted_at=NULL")
            .bind(&input.id).bind(&input.folder_id).bind(&input.protocol).bind(&input.name).bind(&input.host).bind(input.port).bind(&input.username).bind(&input.auth_type).bind(credential_ref).bind(&input.private_key_path).bind(&input.certificate_path).bind(&input.host_key_policy).bind(&input.note).bind(serde_json::to_string(&input.tags).unwrap_or_else(|_| "[]".into())).bind(&input.encoding).bind(&input.startup_command).bind(&input.proxy_id).bind(serde_json::to_string(&input.environment).unwrap_or_else(|_|"{}".into())).bind(&created).bind(&now).execute(&self.pool).await?;
        self.get_connection(&input.id).await
    }

    pub async fn insert_connection(
        &self,
        input: &SaveConnectionInput,
        credential_ref: Option<&str>,
    ) -> AppResult<ConnectionProfile> {
        validate_connection(input)?;
        let now = Utc::now().to_rfc3339();
        sqlx::query("INSERT INTO connections (id,folder_id,protocol,name,host,port,username,auth_type,credential_ref,private_key_path,certificate_path,host_key_policy,note,tags,encoding,startup_command,proxy_id,environment,created_at,updated_at,deleted_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,NULL)")
            .bind(&input.id).bind(&input.folder_id).bind(&input.protocol).bind(&input.name).bind(&input.host).bind(input.port).bind(&input.username).bind(&input.auth_type).bind(credential_ref).bind(&input.private_key_path).bind(&input.certificate_path).bind(&input.host_key_policy).bind(&input.note).bind(serde_json::to_string(&input.tags).unwrap_or_else(|_| "[]".into())).bind(&input.encoding).bind(&input.startup_command).bind(&input.proxy_id).bind(serde_json::to_string(&input.environment).unwrap_or_else(|_|"{}".into())).bind(&now).bind(&now).execute(&self.pool).await?;
        self.get_connection(&input.id).await
    }

    pub async fn delete_connection(&self, id: &str) -> AppResult<()> {
        let result = sqlx::query("UPDATE connections SET deleted_at=? WHERE id=?")
            .bind(Utc::now().to_rfc3339())
            .bind(id)
            .execute(&self.pool)
            .await?;
        if result.rows_affected() == 0 {
            return Err(AppError::NotFound(id.into()));
        }
        Ok(())
    }

    pub async fn restore_connection(&self, id: &str) -> AppResult<()> {
        let affected=sqlx::query("UPDATE connections SET deleted_at=NULL,updated_at=? WHERE id=? AND deleted_at IS NOT NULL").bind(Utc::now().to_rfc3339()).bind(id).execute(&self.pool).await?.rows_affected();
        if affected == 0 {
            return Err(AppError::NotFound(id.into()));
        }
        Ok(())
    }
    pub async fn purge_connection(&self, id: &str) -> AppResult<()> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query("UPDATE proxies SET jump_connection_id=NULL WHERE jump_connection_id=?")
            .bind(id)
            .execute(&mut *transaction)
            .await?;
        sqlx::query("DELETE FROM command_history WHERE connection_id=?")
            .bind(id)
            .execute(&mut *transaction)
            .await?;
        sqlx::query("DELETE FROM workspace_state WHERE key IN (?,?,?)")
            .bind(format!("cnshell.protocol.{id}"))
            .bind(format!("cnshell.rdp.{id}"))
            .bind(format!("cnshell.serial.{id}"))
            .execute(&mut *transaction)
            .await?;
        let affected = sqlx::query("DELETE FROM connections WHERE id=? AND deleted_at IS NOT NULL")
            .bind(id)
            .execute(&mut *transaction)
            .await?
            .rows_affected();
        if affected == 0 {
            return Err(AppError::NotFound(id.into()));
        }
        transaction.commit().await?;
        Ok(())
    }

    pub async fn folders(&self) -> AppResult<Vec<Folder>> {
        Ok(sqlx::query_as("SELECT id,name,parent_id,sort_order FROM folders WHERE deleted_at IS NULL ORDER BY sort_order,name").fetch_all(&self.pool).await?)
    }
    pub async fn save_folder(
        &self,
        id: &str,
        name: &str,
        parent_id: Option<&str>,
    ) -> AppResult<Folder> {
        if id.is_empty() || id.len() > 128 || name.trim().is_empty() || name.len() > 256 {
            return Err(AppError::Validation("文件夹 ID 或名称无效".into()));
        }
        if let Some(parent) = parent_id {
            if parent == id {
                return Err(AppError::Validation("文件夹不能作为自己的上级".into()));
            }
            let exists: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM folders WHERE id=? AND deleted_at IS NULL",
            )
            .bind(parent)
            .fetch_one(&self.pool)
            .await?;
            if exists == 0 {
                return Err(AppError::NotFound(format!("上级文件夹 {parent}")));
            }
            let creates_cycle: i64 = sqlx::query_scalar("WITH RECURSIVE descendants(id) AS (SELECT id FROM folders WHERE parent_id=? AND deleted_at IS NULL UNION ALL SELECT folders.id FROM folders JOIN descendants ON folders.parent_id=descendants.id WHERE folders.deleted_at IS NULL) SELECT COUNT(*) FROM descendants WHERE id=?")
                .bind(id).bind(parent).fetch_one(&self.pool).await?;
            if creates_cycle > 0 {
                return Err(AppError::Validation("文件夹层级不能形成循环".into()));
            }
        }
        let sort_order: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(sort_order),-1)+1 FROM folders WHERE deleted_at IS NULL",
        )
        .fetch_one(&self.pool)
        .await?;
        sqlx::query("INSERT INTO folders(id,name,parent_id,sort_order,deleted_at)VALUES(?,?,?,?,NULL)ON CONFLICT(id)DO UPDATE SET name=excluded.name,parent_id=excluded.parent_id,deleted_at=NULL").bind(id).bind(name.trim()).bind(parent_id).bind(sort_order).execute(&self.pool).await?;
        sqlx::query_as("SELECT id,name,parent_id,sort_order FROM folders WHERE id=?")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::from)
    }
    pub async fn delete_folder(&self, id: &str) -> AppResult<()> {
        let mut transaction = self.pool.begin().await?;
        let exists: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM folders WHERE id=? AND deleted_at IS NULL")
                .bind(id)
                .fetch_one(&mut *transaction)
                .await?;
        if exists == 0 {
            return Err(AppError::NotFound(format!("文件夹 {id}")));
        }
        sqlx::query("WITH RECURSIVE subtree(id) AS (SELECT id FROM folders WHERE id=? AND deleted_at IS NULL UNION ALL SELECT folders.id FROM folders JOIN subtree ON folders.parent_id=subtree.id WHERE folders.deleted_at IS NULL) UPDATE connections SET folder_id=NULL WHERE folder_id IN (SELECT id FROM subtree)")
            .bind(id).execute(&mut *transaction).await?;
        sqlx::query("WITH RECURSIVE subtree(id) AS (SELECT id FROM folders WHERE id=? AND deleted_at IS NULL UNION ALL SELECT folders.id FROM folders JOIN subtree ON folders.parent_id=subtree.id WHERE folders.deleted_at IS NULL) UPDATE folders SET deleted_at=? WHERE id IN (SELECT id FROM subtree)")
            .bind(id).bind(Utc::now().to_rfc3339()).execute(&mut *transaction).await?;
        transaction.commit().await?;
        Ok(())
    }
    pub async fn move_connection(&self, id: &str, folder_id: Option<&str>) -> AppResult<()> {
        if let Some(folder) = folder_id {
            let exists: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM folders WHERE id=? AND deleted_at IS NULL",
            )
            .bind(folder)
            .fetch_one(&self.pool)
            .await?;
            if exists == 0 {
                return Err(AppError::NotFound(format!("文件夹 {folder}")));
            }
        }
        let affected = sqlx::query(
            "UPDATE connections SET folder_id=?,updated_at=? WHERE id=? AND deleted_at IS NULL",
        )
        .bind(folder_id)
        .bind(Utc::now().to_rfc3339())
        .bind(id)
        .execute(&self.pool)
        .await?
        .rows_affected();
        if affected == 0 {
            return Err(AppError::NotFound(id.into()));
        }
        Ok(())
    }
    pub async fn mark_connected(&self, id: &str) -> AppResult<()> {
        sqlx::query("UPDATE connections SET last_connected_at=? WHERE id=?")
            .bind(Utc::now().to_rfc3339())
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn known_host(&self, host: &str, port: i64) -> AppResult<Option<(String, String)>> {
        Ok(
            sqlx::query("SELECT algorithm,fingerprint FROM known_hosts WHERE host=? AND port=?")
                .bind(host)
                .bind(port)
                .fetch_optional(&self.pool)
                .await?
                .map(|row| (row.get("algorithm"), row.get("fingerprint"))),
        )
    }

    pub async fn trust_host(
        &self,
        host: &str,
        port: i64,
        algorithm: &str,
        fingerprint: &str,
    ) -> AppResult<()> {
        sqlx::query("INSERT INTO known_hosts(host,port,algorithm,fingerprint,updated_at) VALUES(?,?,?,?,?) ON CONFLICT(host,port) DO UPDATE SET algorithm=excluded.algorithm,fingerprint=excluded.fingerprint,updated_at=excluded.updated_at")
            .bind(host).bind(port).bind(algorithm).bind(fingerprint).bind(Utc::now().to_rfc3339()).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn transfer_by_id(&self, id: &str) -> AppResult<Option<TransferTask>> {
        Ok(sqlx::query_as("SELECT id,session_id,connection_id,direction,source,destination,total_bytes,transferred_bytes,status,conflict_policy,error,created_at FROM transfer_tasks WHERE id=?").bind(id).fetch_optional(&self.pool).await?)
    }
    pub async fn transfers(&self) -> AppResult<Vec<TransferTask>> {
        Ok(sqlx::query_as("SELECT id,session_id,connection_id,direction,source,destination,total_bytes,transferred_bytes,status,conflict_policy,error,created_at FROM transfer_tasks ORDER BY created_at DESC").fetch_all(&self.pool).await?)
    }

    pub async fn upsert_transfer(&self, task: &TransferTask) -> AppResult<()> {
        sqlx::query("INSERT INTO transfer_tasks(id,session_id,connection_id,direction,source,destination,total_bytes,transferred_bytes,status,conflict_policy,error,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET created_at=excluded.created_at,session_id=excluded.session_id,connection_id=excluded.connection_id,destination=excluded.destination,total_bytes=excluded.total_bytes,transferred_bytes=excluded.transferred_bytes,status=excluded.status,error=excluded.error")
            .bind(&task.id).bind(&task.session_id).bind(&task.connection_id).bind(&task.direction).bind(&task.source).bind(&task.destination).bind(task.total_bytes).bind(task.transferred_bytes).bind(&task.status).bind(&task.conflict_policy).bind(&task.error).bind(&task.created_at).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn get_settings(&self) -> AppResult<AppSettings> {
        let value = sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key='app'")
            .fetch_optional(&self.pool)
            .await?;
        Ok(value
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default())
    }

    pub async fn save_settings(&self, settings: &AppSettings) -> AppResult<()> {
        let value = serde_json::to_string(settings)
            .map_err(|error| AppError::Storage(error.to_string()))?;
        sqlx::query("INSERT INTO settings(key,value) VALUES('app',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value").bind(value).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn proxies(&self) -> AppResult<Vec<ProxyProfile>> {
        let rows=sqlx::query("SELECT id,name,type,host,port,username,jump_connection_id,credential_ref FROM proxies ORDER BY name").fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|row| ProxyProfile {
                id: row.get("id"),
                name: row.get("name"),
                proxy_type: row.get("type"),
                host: row.get("host"),
                port: row.get("port"),
                username: row.get("username"),
                jump_connection_id: row.get("jump_connection_id"),
                has_credential: row.get::<Option<String>, _>("credential_ref").is_some(),
            })
            .collect())
    }
    pub async fn get_proxy(&self, id: &str) -> AppResult<ProxyProfile> {
        self.proxies()
            .await?
            .into_iter()
            .find(|item| item.id == id)
            .ok_or_else(|| AppError::NotFound(format!("代理 {id}")))
    }
    pub async fn save_proxy(
        &self,
        input: &SaveProxyInput,
        credential_ref: Option<&str>,
    ) -> AppResult<ProxyProfile> {
        validate_proxy(input)?;
        if input.proxy_type == "sshJump" {
            let jump_id = input.jump_connection_id.as_deref().unwrap_or("");
            let protocol: Option<String> = sqlx::query_scalar(
                "SELECT protocol FROM connections WHERE id=? AND deleted_at IS NULL",
            )
            .bind(jump_id)
            .fetch_optional(&self.pool)
            .await?;
            if protocol.as_deref() != Some("ssh") {
                return Err(AppError::Validation("跳板连接不存在或不是 SSH 连接".into()));
            }
        }
        let now = Utc::now().to_rfc3339();
        sqlx::query("INSERT INTO proxies(id,name,type,host,port,username,credential_ref,jump_connection_id,created_at,updated_at)VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id)DO UPDATE SET name=excluded.name,type=excluded.type,host=excluded.host,port=excluded.port,username=excluded.username,credential_ref=CASE WHEN excluded.type='sshJump' OR excluded.username IS NULL OR excluded.username='' THEN NULL ELSE COALESCE(excluded.credential_ref,proxies.credential_ref) END,jump_connection_id=excluded.jump_connection_id,updated_at=excluded.updated_at").bind(&input.id).bind(&input.name).bind(&input.proxy_type).bind(&input.host).bind(input.port).bind(&input.username).bind(credential_ref).bind(&input.jump_connection_id).bind(&now).bind(&now).execute(&self.pool).await?;
        self.get_proxy(&input.id).await
    }
    pub async fn delete_proxy(&self, id: &str) -> AppResult<()> {
        let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM connections WHERE proxy_id=?")
            .bind(id)
            .fetch_one(&self.pool)
            .await?;
        if used > 0 {
            return Err(AppError::Validation(
                "该代理仍被连接或已删除项目使用".into(),
            ));
        }
        let affected = sqlx::query("DELETE FROM proxies WHERE id=?")
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        if affected == 0 {
            return Err(AppError::NotFound(format!("代理 {id}")));
        }
        Ok(())
    }
    pub async fn forwards(&self, connection_id: &str) -> AppResult<Vec<PortForward>> {
        let mut items:Vec<PortForward>=sqlx::query_as("SELECT id,connection_id,type,bind_host,bind_port,destination_host,destination_port,auto_start FROM port_forwards WHERE connection_id=? ORDER BY bind_port").bind(connection_id).fetch_all(&self.pool).await?;
        for item in &mut items {
            item.status = Some("stopped".into());
        }
        Ok(items)
    }
    pub async fn get_forward(&self, id: &str) -> AppResult<PortForward> {
        let mut item:PortForward=sqlx::query_as("SELECT id,connection_id,type,bind_host,bind_port,destination_host,destination_port,auto_start FROM port_forwards WHERE id=?").bind(id).fetch_optional(&self.pool).await?.ok_or_else(||AppError::NotFound(format!("隧道 {id}")))?;
        item.status = Some("stopped".into());
        Ok(item)
    }
    pub async fn save_forward(&self, input: &PortForward) -> AppResult<PortForward> {
        validate_forward(input)?;
        sqlx::query("INSERT INTO port_forwards(id,connection_id,type,bind_host,bind_port,destination_host,destination_port,auto_start)VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(id)DO UPDATE SET type=excluded.type,bind_host=excluded.bind_host,bind_port=excluded.bind_port,destination_host=excluded.destination_host,destination_port=excluded.destination_port,auto_start=excluded.auto_start").bind(&input.id).bind(&input.connection_id).bind(&input.forward_type).bind(&input.bind_host).bind(input.bind_port).bind(&input.destination_host).bind(input.destination_port).bind(input.auto_start).execute(&self.pool).await?;
        self.get_forward(&input.id).await
    }
    pub async fn delete_forward(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM port_forwards WHERE id=?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
    pub async fn snippets(&self) -> AppResult<Vec<CommandSnippet>> {
        let rows=sqlx::query("SELECT id,name,command,description,tags,sort_order FROM command_snippets ORDER BY sort_order,name").fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|row| CommandSnippet {
                id: row.get("id"),
                name: row.get("name"),
                command: row.get("command"),
                description: row.get("description"),
                tags: serde_json::from_str(row.get::<String, _>("tags").as_str())
                    .unwrap_or_default(),
                sort_order: row.get("sort_order"),
            })
            .collect())
    }
    pub async fn save_snippet(&self, input: &CommandSnippet) -> AppResult<CommandSnippet> {
        if input.id.is_empty()
            || input.id.len() > 128
            || input.name.trim().is_empty()
            || input.name.len() > 256
            || input.command.trim().is_empty()
            || input.command.len() > 64 * 1024
            || input.description.len() > 4096
            || input.tags.len() > 100
            || input.tags.iter().any(|tag| tag.len() > 256)
        {
            return Err(AppError::Validation(
                "快捷命令字段无效或超过长度限制".into(),
            ));
        }
        sqlx::query("INSERT INTO command_snippets(id,name,command,description,tags,sort_order)VALUES(?,?,?,?,?,?)ON CONFLICT(id)DO UPDATE SET name=excluded.name,command=excluded.command,description=excluded.description,tags=excluded.tags,sort_order=excluded.sort_order").bind(&input.id).bind(&input.name).bind(&input.command).bind(&input.description).bind(serde_json::to_string(&input.tags).unwrap_or_else(|_|"[]".into())).bind(input.sort_order).execute(&self.pool).await?;
        Ok(input.clone())
    }
    pub async fn delete_snippet(&self, id: &str) -> AppResult<()> {
        sqlx::query("DELETE FROM command_snippets WHERE id=?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
    pub async fn history_summary(
        &self,
        connection_id: &str,
    ) -> AppResult<Vec<CommandHistorySummary>> {
        sqlx::query("SELECT command,COUNT(*) AS count,MAX(created_at) AS last_used_at FROM command_history WHERE connection_id=? GROUP BY command ORDER BY last_used_at DESC LIMIT 20")
            .bind(connection_id)
            .fetch_all(&self.pool)
            .await
            .map(|rows| {
                rows.into_iter()
                    .map(|row| CommandHistorySummary {
                        command: row.get("command"),
                        count: row.get("count"),
                        last_used_at: row.get("last_used_at"),
                    })
                    .collect()
            })
            .map_err(Into::into)
    }
    pub async fn add_history(&self, connection_id: &str, command: &str) -> AppResult<()> {
        if command.len() > 64 * 1024 {
            return Err(AppError::Validation("单条命令历史不能超过 64 KB".into()));
        }
        if command.trim().is_empty() || looks_sensitive(command) {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO command_history(id,connection_id,command,created_at)VALUES(?,?,?,?)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(connection_id)
        .bind(command)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await?;
        sqlx::query("DELETE FROM command_history WHERE id IN (SELECT id FROM command_history WHERE connection_id=? ORDER BY created_at DESC LIMIT -1 OFFSET 500)").bind(connection_id).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn history(&self, connection_id: &str) -> AppResult<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT command FROM command_history WHERE connection_id=? ORDER BY created_at DESC LIMIT 500").bind(connection_id).fetch_all(&self.pool).await?)
    }
    pub async fn clear_history(&self) -> AppResult<u64> {
        Ok(sqlx::query("DELETE FROM command_history")
            .execute(&self.pool)
            .await?
            .rows_affected())
    }
    pub async fn save_workspace(&self, value: &serde_json::Value) -> AppResult<()> {
        let serialized = value.to_string();
        if serialized.len() > 1024 * 1024 {
            return Err(AppError::Validation("工作区状态不能超过 1 MB".into()));
        }
        sqlx::query("INSERT INTO workspace_state(key,value,updated_at)VALUES('main',?,?)ON CONFLICT(key)DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at").bind(serialized).bind(Utc::now().to_rfc3339()).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn load_workspace(&self) -> AppResult<Option<serde_json::Value>> {
        let value =
            sqlx::query_scalar::<_, String>("SELECT value FROM workspace_state WHERE key='main'")
                .fetch_optional(&self.pool)
                .await?;
        value
            .map(|v| serde_json::from_str(&v).map_err(|error| AppError::Storage(error.to_string())))
            .transpose()
    }
    pub async fn save_automation_run(&self, run: &AutomationRunRecord) -> AppResult<()> {
        let results = serde_json::to_string(&run.results)
            .map_err(|error| AppError::Storage(error.to_string()))?;
        let mut transaction = self.pool.begin().await?;
        sqlx::query("INSERT OR REPLACE INTO automation_runs(id,plan_id,plan_name,connection_id,source,schedule_id,started_at,finished_at,status,results,error)VALUES(?,?,?,?,?,?,?,?,?,?,?)")
            .bind(&run.id)
            .bind(&run.plan_id)
            .bind(&run.plan_name)
            .bind(&run.connection_id)
            .bind(&run.source)
            .bind(&run.schedule_id)
            .bind(&run.started_at)
            .bind(&run.finished_at)
            .bind(&run.status)
            .bind(results)
            .bind(&run.error)
            .execute(&mut *transaction)
            .await?;
        sqlx::query("DELETE FROM automation_runs WHERE id NOT IN (SELECT id FROM automation_runs ORDER BY started_at DESC LIMIT 100)")
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        Ok(())
    }
    pub async fn automation_runs(&self) -> AppResult<Vec<AutomationRunRecord>> {
        let rows = sqlx::query("SELECT id,plan_id,plan_name,connection_id,source,schedule_id,started_at,finished_at,status,results,error FROM automation_runs ORDER BY started_at DESC LIMIT 100")
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter()
            .map(|row| {
                let results: String = row.get("results");
                Ok(AutomationRunRecord {
                    id: row.get("id"),
                    plan_id: row.get("plan_id"),
                    plan_name: row.get("plan_name"),
                    connection_id: row.get("connection_id"),
                    source: row.get("source"),
                    schedule_id: row.get("schedule_id"),
                    started_at: row.get("started_at"),
                    finished_at: row.get("finished_at"),
                    status: row.get("status"),
                    results: serde_json::from_str(&results)
                        .map_err(|error| AppError::Storage(error.to_string()))?,
                    error: row.get("error"),
                })
            })
            .collect()
    }
    pub async fn clear_automation_runs(&self) -> AppResult<()> {
        sqlx::query("DELETE FROM automation_runs")
            .execute(&self.pool)
            .await?;
        Ok(())
    }
    pub async fn save_named_state(&self, key: &str, value: &serde_json::Value) -> AppResult<()> {
        if !key.starts_with("cnshell.") {
            return Err(AppError::Validation("状态键无效".into()));
        }
        let serialized = value.to_string();
        if serialized.len() > 1024 * 1024 {
            return Err(AppError::Validation("状态内容不能超过 1 MB".into()));
        }
        sqlx::query("INSERT INTO workspace_state(key,value,updated_at)VALUES(?,?,?)ON CONFLICT(key)DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at")
            .bind(key).bind(serialized).bind(Utc::now().to_rfc3339()).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn load_named_state<T: serde::de::DeserializeOwned>(
        &self,
        key: &str,
    ) -> AppResult<Option<T>> {
        if !key.starts_with("cnshell.") {
            return Err(AppError::Validation("状态键无效".into()));
        }
        let value =
            sqlx::query_scalar::<_, String>("SELECT value FROM workspace_state WHERE key=?")
                .bind(key)
                .fetch_optional(&self.pool)
                .await?;
        value
            .map(|json| {
                serde_json::from_str(&json).map_err(|error| AppError::Storage(error.to_string()))
            })
            .transpose()
    }

    pub async fn delete_named_state(&self, key: &str) -> AppResult<()> {
        if !key.starts_with("cnshell.") {
            return Err(AppError::Validation("状态键无效".into()));
        }
        sqlx::query("DELETE FROM workspace_state WHERE key=?")
            .bind(key)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

fn backup_database_files(path: &Path) -> AppResult<()> {
    if !path.exists() {
        return Ok(());
    }
    copy_database_file_with_retry(
        path,
        &path.with_extension(format!(
            "{}.backup",
            path.extension()
                .and_then(|value| value.to_str())
                .unwrap_or("sqlite")
        )),
    )?;
    for suffix in ["-wal", "-shm"] {
        let sidecar = std::path::PathBuf::from(format!("{}{suffix}", path.display()));
        if sidecar.exists() {
            let result = copy_database_file_with_retry(
                &sidecar,
                &std::path::PathBuf::from(format!("{}.backup", sidecar.display())),
            );
            // SQLite may remove WAL sidecars immediately after the final pool closes.
            // A sidecar that disappears between `exists` and `copy` no longer needs backup.
            if let Err(error) = result
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return Err(error.into());
            }
        }
    }
    Ok(())
}

fn copy_database_file_with_retry(source: &Path, destination: &Path) -> std::io::Result<()> {
    const WINDOWS_RETRIES: usize = 10;
    const WINDOWS_RETRY_DELAY: Duration = Duration::from_millis(25);

    let mut retries = 0;
    loop {
        match std::fs::copy(source, destination) {
            Ok(_) => return Ok(()),
            Err(error)
                if retries < WINDOWS_RETRIES && windows_backup_copy_error_is_transient(&error) =>
            {
                retries += 1;
                std::thread::sleep(WINDOWS_RETRY_DELAY);
            }
            Err(error) => return Err(error),
        }
    }
}

fn windows_backup_copy_error_is_transient(error: &std::io::Error) -> bool {
    cfg!(target_os = "windows")
        && (matches!(
            error.kind(),
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::WouldBlock
        ) || matches!(error.raw_os_error(), Some(5 | 32 | 33)))
}

fn connection_from_row(row: SqliteRow) -> ConnectionProfile {
    ConnectionProfile {
        id: row.get("id"),
        folder_id: row.get("folder_id"),
        protocol: row.get("protocol"),
        name: row.get("name"),
        host: row.get("host"),
        port: row.get("port"),
        username: row.get("username"),
        auth_type: row.get("auth_type"),
        private_key_path: row.get("private_key_path"),
        certificate_path: row.get("certificate_path"),
        host_key_policy: row.get("host_key_policy"),
        note: row.get("note"),
        tags: serde_json::from_str(row.get::<String, _>("tags").as_str()).unwrap_or_default(),
        encoding: row.get("encoding"),
        startup_command: row.get("startup_command"),
        proxy_id: row.get("proxy_id"),
        environment: serde_json::from_str(row.get::<String, _>("environment").as_str())
            .unwrap_or_default(),
        has_credential: row.get::<Option<String>, _>("credential_ref").is_some(),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
        last_connected_at: row.get("last_connected_at"),
    }
}

fn looks_sensitive(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    [
        "password=",
        "passwd ",
        "token=",
        "secret=",
        "api_key=",
        "api-key=",
        "authorization:",
        "private_key=",
        "access_key=",
        "secret_access_key",
        "sshpass ",
        "curl -u ",
        "curl --user ",
        "mysql -p",
        "psql postgresql://",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub fn validate_connection(input: &SaveConnectionInput) -> AppResult<()> {
    validate_profile(input, false)
}

// Only the importer can persist an incomplete key selection. Normal saves
// still require local files, and authentication refuses missing key paths.
pub fn validate_profile(input: &SaveConnectionInput, importing: bool) -> AppResult<()> {
    if input.id.is_empty()
        || input.id.len() > 128
        || input.name.len() > 256
        || input.host.len() > 1024
        || input.username.len() > 256
        || input.note.len() > 64 * 1024
        || input.tags.len() > 100
        || input.tags.iter().any(|tag| tag.len() > 256)
        || input
            .startup_command
            .as_ref()
            .is_some_and(|value| value.len() > 64 * 1024)
        || input
            .private_key_path
            .as_ref()
            .is_some_and(|value| value.len() > 16 * 1024)
        || input
            .certificate_path
            .as_ref()
            .is_some_and(|value| value.len() > 16 * 1024)
        || input
            .credential
            .as_ref()
            .is_some_and(|value| value.len() > 16 * 1024)
    {
        return Err(AppError::Validation("连接字段超过长度限制".into()));
    }
    if input.name.trim().is_empty() {
        return Err(AppError::Validation("名称不能为空".into()));
    }
    if input.host.trim().is_empty()
        || input
            .host
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(AppError::Validation("主机地址无效".into()));
    }
    if !["local", "serial"].contains(&input.protocol.as_str()) && !(1..=65535).contains(&input.port)
    {
        return Err(AppError::Validation("端口必须在 1 到 65535 之间".into()));
    }
    if input.username.trim().is_empty() || input.username.chars().any(char::is_control) {
        return Err(AppError::Validation("用户名不能为空或包含控制字符".into()));
    }
    if !["ssh", "rdp", "local", "telnet", "serial"].contains(&input.protocol.as_str()) {
        return Err(AppError::Validation("不支持的协议".into()));
    }
    if input.protocol == "local" {
        if input.port != 0 && input.port != 22 {
            return Err(AppError::Validation("本地 Shell 不需要网络端口".into()));
        }
        if input.auth_type != "none" && input.auth_type != "password" {
            return Err(AppError::Validation("本地 Shell 不支持该认证方式".into()));
        }
        return Ok(());
    }
    if input.protocol == "telnet" {
        if input.auth_type != "none" {
            return Err(AppError::Validation(
                "Telnet 不支持认证方式，也不会保存密码".into(),
            ));
        }
        if input
            .credential
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        {
            return Err(AppError::Validation("Telnet 不允许保存密码".into()));
        }
        return Ok(());
    }
    if input.protocol == "serial" {
        if !crate::serial::valid_device_path(&input.host) {
            return Err(AppError::Validation("Serial 设备路径无效".into()));
        }
        if !(300..=4_000_000).contains(&input.port) {
            return Err(AppError::Validation(
                "串口波特率必须在 300 到 4000000 之间".into(),
            ));
        }
        if input.auth_type != "none"
            || input
                .credential
                .as_deref()
                .is_some_and(|value| !value.is_empty())
        {
            return Err(AppError::Validation(
                "Serial 连接不使用或保存认证凭据".into(),
            ));
        }
    }
    if input.protocol == "ssh"
        && ![
            "password",
            "privateKey",
            "sshCertificate",
            "sshAgent",
            "fido2Agent",
        ]
        .contains(&input.auth_type.as_str())
    {
        return Err(AppError::Validation("SSH 认证方式无效".into()));
    }
    if !importing
        && input.auth_type == "privateKey"
        && input.private_key_path.as_deref().unwrap_or("").is_empty()
    {
        return Err(AppError::Validation("私钥认证必须选择私钥文件".into()));
    }
    if !importing
        && input.auth_type == "sshCertificate"
        && (input.private_key_path.as_deref().unwrap_or("").is_empty()
            || input.certificate_path.as_deref().unwrap_or("").is_empty())
    {
        return Err(AppError::Validation(
            "SSH Certificate 认证必须同时选择私钥与证书文件".into(),
        ));
    }
    if !["strict", "acceptNew"].contains(&input.host_key_policy.as_str()) {
        return Err(AppError::Validation("主机密钥策略无效".into()));
    }
    if input.encoding != "UTF-8" {
        return Err(AppError::Validation("当前版本仅支持 UTF-8 终端编码".into()));
    }
    validate_environment(&input.environment)?;
    Ok(())
}

pub fn validate_environment(
    environment: &std::collections::BTreeMap<String, String>,
) -> AppResult<()> {
    if environment.iter().any(|(key, value)| {
        key.is_empty()
            || key.len() > 128
            || value.len() > 4096
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    }) {
        return Err(AppError::Validation("终端环境变量名称或值无效".into()));
    }
    Ok(())
}

pub fn validate_proxy(input: &SaveProxyInput) -> AppResult<()> {
    if input.id.is_empty()
        || input.id.len() > 128
        || input.name.trim().is_empty()
        || input.name.len() > 256
        || input.host.len() > 1024
        || input
            .username
            .as_ref()
            .is_some_and(|value| value.len() > 256)
        || input
            .credential
            .as_ref()
            .is_some_and(|value| value.len() > 16 * 1024)
    {
        return Err(AppError::Validation("代理字段无效或超过长度限制".into()));
    }
    match input.proxy_type.as_str() {
        "socks5" | "http" => {
            if input.host.trim().is_empty() {
                return Err(AppError::Validation("代理主机不能为空".into()));
            }
            if !(1..=65535).contains(&input.port) {
                return Err(AppError::Validation("代理端口无效".into()));
            }
        }
        "sshJump" => {
            if input.jump_connection_id.as_deref().unwrap_or("").is_empty() {
                return Err(AppError::Validation("请选择 SSH 跳板连接".into()));
            }
        }
        _ => return Err(AppError::Validation("代理类型无效".into())),
    }
    Ok(())
}

fn validate_forward(input: &PortForward) -> AppResult<()> {
    if !["local", "remote", "dynamic"].contains(&input.forward_type.as_str()) {
        return Err(AppError::Validation("端口转发类型无效".into()));
    }
    if input.bind_host.trim().is_empty() || !(1..=65535).contains(&input.bind_port) {
        return Err(AppError::Validation("监听地址或端口无效".into()));
    }
    if input.forward_type != "dynamic"
        && (input
            .destination_host
            .as_deref()
            .unwrap_or("")
            .trim()
            .is_empty()
            || !matches!(input.destination_port, Some(1..=65535)))
    {
        return Err(AppError::Validation("目标地址或端口无效".into()));
    }
    Ok(())
}

pub fn validate_settings(settings: &AppSettings) -> AppResult<()> {
    if !["system", "dark", "light", "highContrast"].contains(&settings.theme.as_str()) {
        return Err(AppError::Validation("主题设置无效".into()));
    }
    if ![90, 100, 110, 125].contains(&settings.interface_scale_percent) {
        return Err(AppError::Validation("界面缩放设置无效".into()));
    }
    if ![1000, 2000, 5000].contains(&settings.monitor_interval_ms) {
        return Err(AppError::Validation("监控刷新间隔无效".into()));
    }
    validate_terminal_preferences(&settings.terminal)?;
    if settings.terminal_overrides.len() > 10_000
        || settings.terminal_overrides.iter().any(|(id, preferences)| {
            id.is_empty() || id.len() > 128 || validate_terminal_preferences(preferences).is_err()
        })
    {
        return Err(AppError::Validation("连接终端偏好无效".into()));
    }
    Ok(())
}

fn validate_terminal_preferences(preferences: &TerminalPreferences) -> AppResult<()> {
    if !["system", "menlo", "monaco", "courier"].contains(&preferences.font_family.as_str())
        || !(10..=24).contains(&preferences.font_size)
        || !(1.0..=2.0).contains(&preferences.line_height)
        || ![1_000, 10_000, 50_000, 100_000].contains(&preferences.scrollback)
        || !["block", "underline", "bar"].contains(&preferences.cursor_style.as_str())
        || !["cnshell", "classic", "solarizedDark", "light"]
            .contains(&preferences.color_scheme.as_str())
    {
        return Err(AppError::Validation("终端偏好无效".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_fido2_agent_as_a_distinct_credentialless_authentication_mode() {
        let input = SaveConnectionInput {
            id: "fido2".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "FIDO2".into(),
            host: "host".into(),
            port: 22,
            username: "root".into(),
            auth_type: "fido2Agent".into(),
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
        assert!(validate_connection(&input).is_ok());
    }

    #[test]
    fn rejects_invalid_port() {
        let input = SaveConnectionInput {
            id: "1".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "x".into(),
            host: "host".into(),
            port: 0,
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
        assert!(validate_connection(&input).is_err());
    }

    #[test]
    fn accepts_local_shell_profile_without_network_port() {
        let input = SaveConnectionInput {
            id: "local".into(),
            folder_id: None,
            protocol: "local".into(),
            name: "本地 Shell".into(),
            host: "localhost".into(),
            port: 0,
            username: "developer".into(),
            auth_type: "none".into(),
            private_key_path: None,
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: String::new(),
            tags: Vec::new(),
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: std::collections::BTreeMap::new(),
            credential: None,
        };
        assert!(validate_connection(&input).is_ok());
    }

    #[test]
    fn telnet_profile_rejects_saved_credentials() {
        let input = SaveConnectionInput {
            id: "telnet".into(),
            folder_id: None,
            protocol: "telnet".into(),
            name: "遗留设备".into(),
            host: "127.0.0.1".into(),
            port: 23,
            username: "anonymous".into(),
            auth_type: "none".into(),
            private_key_path: None,
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: String::new(),
            tags: Vec::new(),
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: std::collections::BTreeMap::new(),
            credential: Some("must-not-be-saved".into()),
        };
        assert!(validate_connection(&input).is_err());
        let mut safe = input;
        safe.credential = None;
        assert!(validate_connection(&safe).is_ok());
    }

    #[test]
    fn serial_profile_requires_a_device_path_and_baud_rate() {
        let input = SaveConnectionInput {
            id: "serial".into(),
            folder_id: None,
            protocol: "serial".into(),
            name: "USB UART".into(),
            host: if cfg!(target_os = "windows") {
                "COM7"
            } else {
                "/dev/cu.usbserial-A"
            }
            .into(),
            port: 115200,
            username: "serial".into(),
            auth_type: "none".into(),
            private_key_path: None,
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: String::new(),
            tags: Vec::new(),
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: Default::default(),
            credential: None,
        };
        assert!(validate_connection(&input).is_ok());
        let mut invalid = input;
        invalid.host = "serial.example".into();
        assert!(validate_connection(&invalid).is_err());
    }
    #[test]
    fn rejects_invalid_settings_and_environment() {
        let mut settings = AppSettings {
            theme: "invented".into(),
            ..Default::default()
        };
        assert!(validate_settings(&settings).is_err());
        settings.theme = "system".into();
        settings.interface_scale_percent = 101;
        assert!(validate_settings(&settings).is_err());
        settings.interface_scale_percent = 100;
        settings.terminal.font_size = 40;
        assert!(validate_settings(&settings).is_err());
        let mut input = SaveConnectionInput {
            id: "1".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "x".into(),
            host: "host".into(),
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
        input.environment.insert("BAD-NAME".into(), "x".into());
        assert!(validate_connection(&input).is_err());
        let proxy = SaveProxyInput {
            id: "proxy".into(),
            name: "bad".into(),
            proxy_type: "socks5".into(),
            host: "host".into(),
            port: 0,
            username: None,
            jump_connection_id: None,
            credential: Some("must-not-be-stored".into()),
        };
        assert!(validate_proxy(&proxy).is_err());
        let mut jump = proxy;
        jump.proxy_type = "sshJump".into();
        jump.host = "".into();
        jump.port = 1080;
        jump.credential = None;
        assert!(validate_proxy(&jump).is_err());
        jump.jump_connection_id = Some("connection".into());
        assert!(validate_proxy(&jump).is_ok());
    }
    #[tokio::test]
    async fn ssh_certificate_fields_validate_and_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("certificate-fields.sqlite"))
            .await
            .unwrap();
        let mut input = SaveConnectionInput {
            id: "certificate".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Certificate".into(),
            host: "example.test".into(),
            port: 22,
            username: "deploy".into(),
            auth_type: "sshCertificate".into(),
            private_key_path: Some("/tmp/id_ed25519".into()),
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: String::new(),
            tags: Vec::new(),
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: Default::default(),
            credential: None,
        };
        assert!(validate_connection(&input).is_err());
        input.certificate_path = Some("/tmp/id_ed25519-cert.pub".into());
        validate_connection(&input).unwrap();
        db.save_connection(&input, None).await.unwrap();
        let saved = db.get_connection("certificate").await.unwrap();
        assert_eq!(saved.auth_type, "sshCertificate");
        assert_eq!(
            saved.certificate_path.as_deref(),
            Some("/tmp/id_ed25519-cert.pub")
        );
    }
    #[test]
    fn sensitive_history_is_detected() {
        for command in [
            "export TOKEN=abc",
            "export AWS_SECRET_ACCESS_KEY=abc",
            "sshpass -p secret ssh host",
            "curl -u user:password https://example.test",
            "mysql -proot",
        ] {
            assert!(
                looks_sensitive(command),
                "missed sensitive command: {command}"
            );
        }
        assert!(!looks_sensitive("uname -a"));
    }
    #[tokio::test]
    async fn rejects_oversized_ipc_payloads() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("limits.sqlite"))
            .await
            .unwrap();
        let mut input = SaveConnectionInput {
            id: "limit".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Server".into(),
            host: "example.test".into(),
            port: 22,
            username: "root".into(),
            auth_type: "sshAgent".into(),
            private_key_path: None,
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: "x".repeat(64 * 1024 + 1),
            tags: vec![],
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: Default::default(),
            credential: None,
        };
        assert!(validate_connection(&input).is_err());
        input.note.clear();
        db.save_connection(&input, None).await.unwrap();
        assert!(
            db.add_history("limit", &"x".repeat(64 * 1024 + 1))
                .await
                .is_err()
        );
        assert!(
            db.save_workspace(&serde_json::json!({"data":"x".repeat(1024*1024+1)}))
                .await
                .is_err()
        );
    }
    #[tokio::test]
    async fn all_command_history_can_be_cleared() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("history.sqlite"))
            .await
            .unwrap();
        let input = SaveConnectionInput {
            id: "history".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Server".into(),
            host: "example.test".into(),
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
        db.add_history(&input.id, "uname -a").await.unwrap();
        db.add_history(&input.id, "uname -a").await.unwrap();
        let summary = db.history_summary(&input.id).await.unwrap();
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].command, "uname -a");
        assert_eq!(summary[0].count, 2);
        assert!(!summary[0].last_used_at.is_empty());
        assert_eq!(db.clear_history().await.unwrap(), 2);
        assert!(db.history(&input.id).await.unwrap().is_empty());
    }
    #[tokio::test]
    async fn automation_run_history_round_trips_and_can_be_cleared() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("automation-runs.sqlite"))
            .await
            .unwrap();
        let run = AutomationRunRecord {
            id: "run-1".into(),
            plan_id: "plan-1".into(),
            plan_name: "Health check".into(),
            connection_id: "server-1".into(),
            source: "scheduled".into(),
            schedule_id: Some("schedule-1".into()),
            started_at: "2026-09-11T01:00:00Z".into(),
            finished_at: "2026-09-11T01:00:01Z".into(),
            status: "completed".into(),
            results: vec![AutomationStepResult {
                step_id: "step-1".into(),
                kind: "command".into(),
                status: "completed".into(),
                started_at: "2026-09-11T01:00:00Z".into(),
                duration_ms: 900,
                output: "ok".into(),
                error: None,
            }],
            error: None,
        };
        db.save_automation_run(&run).await.unwrap();
        let loaded = db.automation_runs().await.unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, run.id);
        assert_eq!(loaded[0].results[0].output, "ok");
        db.clear_automation_runs().await.unwrap();
        assert!(db.automation_runs().await.unwrap().is_empty());
    }
    #[tokio::test]
    async fn completed_transfer_persists_its_renamed_destination() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("transfers.sqlite");
        let db = Database::open(&path).await.unwrap();
        let mut task = TransferTask {
            id: "renamed-transfer".into(),
            session_id: "session".into(),
            connection_id: Some("saved-profile".into()),
            direction: "download".into(),
            source: "/remote/file.txt".into(),
            destination: "/local/file.txt".into(),
            total_bytes: 0,
            transferred_bytes: 0,
            status: "queued".into(),
            conflict_policy: "rename".into(),
            error: None,
            created_at: Utc::now().to_rfc3339(),
        };
        db.upsert_transfer(&task).await.unwrap();
        task.session_id = "reconnected-session".into();
        task.destination = "/local/file (1).txt".into();
        task.total_bytes = 42;
        task.transferred_bytes = 42;
        task.status = "completed".into();
        db.upsert_transfer(&task).await.unwrap();
        db.pool.close().await;
        let reopened = Database::open(&path).await.unwrap();
        let persisted = reopened.transfers().await.unwrap().remove(0);
        assert_eq!(
            reopened
                .transfer_by_id(&task.id)
                .await
                .unwrap()
                .unwrap()
                .session_id,
            "reconnected-session"
        );
        assert_eq!(persisted.destination, task.destination);
        assert_eq!(persisted.status, "completed");
        assert_eq!(persisted.transferred_bytes, 42);
    }

    #[tokio::test]
    async fn named_workspace_remains_independent_and_parse_errors_surface() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("workspace.sqlite"))
            .await
            .unwrap();
        let value = serde_json::json!([{"name":"local"}]);
        db.save_named_state("cnshell.library.v1", &value)
            .await
            .unwrap();
        db.save_workspace(&serde_json::json!({"sessions":[]}))
            .await
            .unwrap();
        sqlx::query("UPDATE workspace_state SET value='{' WHERE key='main'")
            .execute(&db.pool)
            .await
            .unwrap();
        assert!(db.load_workspace().await.is_err());
        assert_eq!(
            db.load_named_state::<serde_json::Value>("cnshell.library.v1")
                .await
                .unwrap(),
            Some(value)
        );
    }
    #[tokio::test]
    async fn migrations_and_connection_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("test.sqlite"))
            .await
            .unwrap();
        let input = SaveConnectionInput {
            id: "roundtrip".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Server".into(),
            host: "example.test".into(),
            port: 22,
            username: "root".into(),
            auth_type: "sshAgent".into(),
            private_key_path: None,
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: "".into(),
            tags: vec!["test".into()],
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: Default::default(),
            credential: None,
        };
        db.save_connection(&input, None).await.unwrap();
        let saved = db.get_connection("roundtrip").await.unwrap();
        assert_eq!(saved.host, "example.test");
        assert_eq!(saved.tags, vec!["test"]);
        assert!(matches!(
            db.get_connection("missing").await,
            Err(AppError::NotFound(_))
        ));
        db.delete_connection("roundtrip").await.unwrap();
        assert!(matches!(
            db.get_connection("roundtrip").await,
            Err(AppError::NotFound(_))
        ));
        db.restore_connection("roundtrip").await.unwrap();
        assert_eq!(
            db.get_connection("roundtrip").await.unwrap().tags,
            vec!["test"]
        );
    }
    #[tokio::test]
    async fn switching_to_ssh_agent_clears_credential_reference() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("auth.sqlite"))
            .await
            .unwrap();
        let mut input = SaveConnectionInput {
            id: "auth".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Server".into(),
            host: "example.test".into(),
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
            credential: None,
        };
        assert!(
            db.save_connection(&input, Some("connection:auth"))
                .await
                .unwrap()
                .has_credential
        );
        input.auth_type = "sshAgent".into();
        assert!(
            !db.save_connection(&input, None)
                .await
                .unwrap()
                .has_credential
        );
    }
    #[tokio::test]
    async fn switching_password_and_private_key_does_not_reuse_old_secret() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("auth-type.sqlite"))
            .await
            .unwrap();
        let mut input = SaveConnectionInput {
            id: "auth".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Server".into(),
            host: "example.test".into(),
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
            credential: None,
        };
        assert!(
            db.save_connection(&input, Some("connection:auth"))
                .await
                .unwrap()
                .has_credential
        );
        input.auth_type = "privateKey".into();
        input.private_key_path = Some("/tmp/key".into());
        assert!(
            !db.save_connection(&input, None)
                .await
                .unwrap()
                .has_credential
        );
    }
    #[tokio::test]
    async fn switching_to_rdp_preserves_password_credential_reference() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("rdp-auth.sqlite"))
            .await
            .unwrap();
        let mut input = SaveConnectionInput {
            id: "remote".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Remote".into(),
            host: "example.test".into(),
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
            credential: None,
        };
        assert!(
            db.save_connection(&input, Some("connection:remote"))
                .await
                .unwrap()
                .has_credential
        );
        input.protocol = "rdp".into();
        input.port = 3389;
        assert!(
            db.save_connection(&input, None)
                .await
                .unwrap()
                .has_credential
        );
    }
    #[tokio::test]
    async fn connection_id_collision_includes_soft_deleted_rows() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("ids.sqlite"))
            .await
            .unwrap();
        let input = SaveConnectionInput {
            id: "reserved".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Server".into(),
            host: "example.test".into(),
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
        assert!(!db.connection_id_exists("reserved").await.unwrap());
        db.insert_connection(&input, None).await.unwrap();
        assert!(db.connection_id_exists("reserved").await.unwrap());
        assert!(db.insert_connection(&input, None).await.is_err());
        db.delete_connection("reserved").await.unwrap();
        assert!(db.connection_id_exists("reserved").await.unwrap());
        assert!(db.insert_connection(&input, None).await.is_err());
    }
    #[tokio::test]
    async fn ssh_jump_proxy_requires_and_round_trips_an_ssh_connection() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("jump.sqlite"))
            .await
            .unwrap();
        let input = SaveConnectionInput {
            id: "jump-host".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Jump".into(),
            host: "jump.example".into(),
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
        let mut proxy = SaveProxyInput {
            id: "jump".into(),
            name: "Jump proxy".into(),
            proxy_type: "sshJump".into(),
            host: "".into(),
            port: 1080,
            username: None,
            jump_connection_id: Some("missing".into()),
            credential: None,
        };
        assert!(db.save_proxy(&proxy, None).await.is_err());
        proxy.jump_connection_id = Some(input.id);
        let saved = db.save_proxy(&proxy, None).await.unwrap();
        assert_eq!(saved.jump_connection_id.as_deref(), Some("jump-host"));
        assert!(saved.host.is_empty());
    }
    #[tokio::test]
    async fn switching_proxy_to_ssh_jump_clears_credential_reference() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("proxy-auth.sqlite"))
            .await
            .unwrap();
        let connection = SaveConnectionInput {
            id: "jump-host".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Jump".into(),
            host: "jump.example".into(),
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
        db.save_connection(&connection, None).await.unwrap();
        let mut proxy = SaveProxyInput {
            id: "proxy".into(),
            name: "Proxy".into(),
            proxy_type: "socks5".into(),
            host: "proxy.example".into(),
            port: 1080,
            username: Some("user".into()),
            jump_connection_id: None,
            credential: None,
        };
        assert!(
            db.save_proxy(&proxy, Some("connection:proxy:proxy"))
                .await
                .unwrap()
                .has_credential
        );
        proxy.proxy_type = "sshJump".into();
        proxy.host.clear();
        proxy.jump_connection_id = Some(connection.id);
        let saved = db.save_proxy(&proxy, None).await.unwrap();
        assert!(!saved.has_credential);
    }
    #[tokio::test]
    async fn clearing_proxy_username_clears_credential_reference() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("proxy-user.sqlite"))
            .await
            .unwrap();
        let mut proxy = SaveProxyInput {
            id: "proxy".into(),
            name: "Proxy".into(),
            proxy_type: "socks5".into(),
            host: "proxy.example".into(),
            port: 1080,
            username: Some("user".into()),
            jump_connection_id: None,
            credential: None,
        };
        assert!(
            db.save_proxy(&proxy, Some("connection:proxy:proxy"))
                .await
                .unwrap()
                .has_credential
        );
        proxy.username = None;
        assert!(!db.save_proxy(&proxy, None).await.unwrap().has_credential);
    }
    #[tokio::test]
    async fn proxy_used_by_soft_deleted_connection_is_preserved_for_restore() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("proxy-trash.sqlite"))
            .await
            .unwrap();
        let proxy = SaveProxyInput {
            id: "proxy".into(),
            name: "Proxy".into(),
            proxy_type: "socks5".into(),
            host: "proxy.example".into(),
            port: 1080,
            username: None,
            jump_connection_id: None,
            credential: None,
        };
        db.save_proxy(&proxy, None).await.unwrap();
        let input = SaveConnectionInput {
            id: "connection".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Server".into(),
            host: "example.test".into(),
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
            proxy_id: Some(proxy.id.clone()),
            environment: Default::default(),
            credential: None,
        };
        db.save_connection(&input, None).await.unwrap();
        db.delete_connection(&input.id).await.unwrap();
        assert!(matches!(
            db.delete_proxy(&proxy.id).await,
            Err(AppError::Validation(_))
        ));
        db.restore_connection(&input.id).await.unwrap();
        assert_eq!(
            db.get_connection(&input.id)
                .await
                .unwrap()
                .proxy_id
                .as_deref(),
            Some("proxy")
        );
    }
    #[test]
    fn validates_forward_types_and_targets() {
        let mut forward = PortForward {
            id: "forward".into(),
            connection_id: "connection".into(),
            forward_type: "dynamic".into(),
            bind_host: "127.0.0.1".into(),
            bind_port: 1080,
            destination_host: None,
            destination_port: None,
            auto_start: false,
            status: None,
            error: None,
        };
        assert!(validate_forward(&forward).is_ok());
        forward.forward_type = "unknown".into();
        assert!(validate_forward(&forward).is_err());
        forward.forward_type = "local".into();
        assert!(validate_forward(&forward).is_err());
        forward.destination_host = Some("example.test".into());
        forward.destination_port = Some(22);
        assert!(validate_forward(&forward).is_ok());
        forward.bind_host.clear();
        assert!(validate_forward(&forward).is_err());
    }
    #[tokio::test]
    async fn unfinished_transfers_require_explicit_retry_after_restart() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("restart.sqlite");
        let db = Database::open(&path).await.unwrap();
        let task = TransferTask {
            id: "unfinished".into(),
            session_id: "session".into(),
            connection_id: Some("saved-profile".into()),
            direction: "download".into(),
            source: "/remote/file".into(),
            destination: "/local/file".into(),
            total_bytes: 100,
            transferred_bytes: 40,
            status: "running".into(),
            conflict_policy: "overwrite".into(),
            error: None,
            created_at: Utc::now().to_rfc3339(),
        };
        db.upsert_transfer(&task).await.unwrap();
        db.pool.close().await;
        let reopened = Database::open(&path).await.unwrap();
        let restored = reopened.transfers().await.unwrap().remove(0);
        assert_eq!(restored.status, "failed");
        assert_eq!(restored.transferred_bytes, 40);
        assert_eq!(restored.connection_id.as_deref(), Some("saved-profile"));
        assert!(restored.error.unwrap().contains("确认后重试"));
    }
    #[tokio::test]
    async fn soft_deleted_connection_can_be_restored_or_permanently_purged() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("trash.sqlite"))
            .await
            .unwrap();
        let input = SaveConnectionInput {
            id: "trash".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Recoverable".into(),
            host: "example.test".into(),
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
        db.add_history("trash", "uname -a").await.unwrap();
        db.save_named_state(
            "cnshell.rdp.trash",
            &serde_json::json!({"drivePath":"/private"}),
        )
        .await
        .unwrap();
        db.delete_connection("trash").await.unwrap();
        assert!(db.list_connections().await.unwrap().is_empty());
        assert_eq!(db.deleted_connections().await.unwrap().len(), 1);
        db.restore_connection("trash").await.unwrap();
        assert_eq!(db.list_connections().await.unwrap().len(), 1);
        db.delete_connection("trash").await.unwrap();
        db.purge_connection("trash").await.unwrap();
        assert!(db.deleted_connections().await.unwrap().is_empty());
        assert!(
            db.load_named_state::<serde_json::Value>("cnshell.rdp.trash")
                .await
                .unwrap()
                .is_none()
        );
    }
    #[tokio::test]
    async fn folder_hierarchy_rejects_cycles_and_deletes_subtrees_safely() {
        let directory = tempfile::tempdir().unwrap();
        let db = Database::open(&directory.path().join("folder-tree.sqlite"))
            .await
            .unwrap();
        assert!(
            db.save_folder("orphan", "Orphan", Some("missing"))
                .await
                .is_err()
        );
        db.save_folder("root", "Root", None).await.unwrap();
        db.save_folder("child", "Child", Some("root"))
            .await
            .unwrap();
        db.save_folder("grandchild", "Grandchild", Some("child"))
            .await
            .unwrap();
        assert!(db.save_folder("root", "Root", Some("root")).await.is_err());
        assert!(
            db.save_folder("root", "Root", Some("grandchild"))
                .await
                .is_err()
        );
        let input = SaveConnectionInput {
            id: "nested-connection".into(),
            folder_id: Some("grandchild".into()),
            protocol: "ssh".into(),
            name: "Nested".into(),
            host: "example.test".into(),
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
        db.delete_folder("root").await.unwrap();
        assert!(db.folders().await.unwrap().is_empty());
        assert_eq!(
            db.get_connection("nested-connection")
                .await
                .unwrap()
                .folder_id,
            None
        );
    }
    #[tokio::test]
    async fn every_historical_schema_upgrades_without_data_loss() {
        use std::borrow::Cow;
        let full = include!(concat!(env!("OUT_DIR"), "/migrations.rs"));
        for count in 1..=full.iter().count() {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join(format!("v{count}.sqlite"));
            let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))
                .unwrap()
                .create_if_missing(true)
                .foreign_keys(true)
                .journal_mode(SqliteJournalMode::Wal);
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(options)
                .await
                .unwrap();
            let partial = sqlx::migrate::Migrator {
                migrations: Cow::Owned(full.iter().take(count).cloned().collect()),
                ..sqlx::migrate::Migrator::DEFAULT
            };
            partial.run(&pool).await.unwrap();
            sqlx::query("INSERT INTO connections(id,protocol,name,host,port,username,auth_type,host_key_policy,note,tags,encoding,created_at,updated_at)VALUES('historical','ssh','Historical','old.example',22,'root','sshAgent','strict','','[]','UTF-8','now','now')").execute(&pool).await.unwrap();
            pool.close().await;
            let upgraded = Database::open(&path).await.unwrap();
            assert_eq!(
                upgraded.get_connection("historical").await.unwrap().host,
                "old.example"
            );
            assert!(path.with_extension("sqlite.backup").exists());
            upgraded.pool.close().await;
        }
    }

    #[tokio::test]
    async fn additive_future_schema_remains_readable_after_release_rollback() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("future.sqlite");
        let db = Database::open(&path).await.unwrap();
        let input = SaveConnectionInput {
            id: "rollback-connection".into(),
            folder_id: None,
            protocol: "ssh".into(),
            name: "Rollback".into(),
            host: "rollback.example".into(),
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
        sqlx::query("ALTER TABLE connections ADD COLUMN future_additive_value TEXT")
            .execute(&db.pool)
            .await
            .unwrap();
        let future_version: i64 =
            sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) + 1 FROM _sqlx_migrations")
                .fetch_one(&db.pool)
                .await
                .unwrap();
        sqlx::query("INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time) VALUES(?, 'future additive migration', TRUE, ?, 0)")
            .bind(future_version)
            .bind(vec![0_u8; 32])
            .execute(&db.pool)
            .await
            .unwrap();
        db.pool.close().await;

        let rolled_back = Database::open(&path).await.unwrap();
        let restored = rolled_back
            .get_connection("rollback-connection")
            .await
            .unwrap();
        assert_eq!(restored.host, "rollback.example");
        assert!(path.with_extension("sqlite.backup").exists());
    }

    #[tokio::test]
    async fn rollback_compatibility_still_rejects_a_modified_known_migration() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("modified.sqlite");
        let db = Database::open(&path).await.unwrap();
        sqlx::query("UPDATE _sqlx_migrations SET checksum=? WHERE version=(SELECT MIN(version) FROM _sqlx_migrations)")
            .bind(vec![0_u8; 32])
            .execute(&db.pool)
            .await
            .unwrap();
        db.pool.close().await;

        let error = Database::open(&path).await.err().unwrap();
        let message = error.to_string();
        assert!(
            message.contains("modified"),
            "unexpected migration error: {message}"
        );
    }
}
