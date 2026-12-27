use crate::{
    AppState,
    db::Database,
    error::{AppError, AppResult},
    models::*,
    monitor::MonitorState,
    sftp::TransferManager,
    ssh::SessionManager,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn connection_list(state: State<'_, AppState>) -> AppResult<Vec<ConnectionProfile>> {
    state.db.list_connections().await
}
#[tauri::command]
pub async fn connection_deleted_list(
    state: State<'_, AppState>,
) -> AppResult<Vec<ConnectionProfile>> {
    state.db.deleted_connections().await
}

#[tauri::command]
pub async fn folder_list(state: State<'_, AppState>) -> AppResult<Vec<Folder>> {
    state.db.folders().await
}
#[tauri::command]
pub async fn folder_save(
    state: State<'_, AppState>,
    id: String,
    name: String,
    parent_id: Option<String>,
) -> AppResult<Folder> {
    state.db.save_folder(&id, &name, parent_id.as_deref()).await
}
#[tauri::command]
pub async fn folder_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::backup::snapshot(&state.db, "删除分组前").await?;
    state.db.delete_folder(&id).await
}
#[tauri::command]
pub async fn connection_move(
    state: State<'_, AppState>,
    id: String,
    folder_id: Option<String>,
) -> AppResult<()> {
    state.db.move_connection(&id, folder_id.as_deref()).await
}

#[tauri::command]
pub async fn ssh_certificate_inspect(path: String) -> AppResult<SshCertificateInfo> {
    crate::certificate::inspect(std::path::Path::new(&path))
}

#[tauri::command]
pub async fn fido2_identity_list() -> AppResult<Vec<Fido2Identity>> {
    tokio::task::spawn_blocking(crate::ssh::list_fido2_identities)
        .await
        .map_err(|error| AppError::Internal(format!("FIDO2 身份检测任务失败：{error}")))?
}

#[tauri::command]
pub async fn connection_save(
    state: State<'_, AppState>,
    input: SaveConnectionInput,
) -> AppResult<ConnectionProfile> {
    crate::db::validate_connection(&input)?;
    state.sessions.invalidate_transport(&input.id);
    let previous_bookmark = crate::bookmark::load(&input.id)?;
    let previous_certificate_bookmark = crate::bookmark::load_certificate(&input.id)?;
    let existing = state.db.get_connection(&input.id).await.ok();
    if existing.is_some() {
        crate::backup::snapshot(&state.db, "修改连接前").await?;
    }
    if input.protocol == "rdp"
        && input.credential.as_deref().unwrap_or("").is_empty()
        && !existing
            .as_ref()
            .is_some_and(|profile| profile.has_credential)
    {
        return Err(AppError::Validation("RDP 连接必须输入密码".into()));
    }
    if input.protocol == "ssh" && matches!(input.auth_type.as_str(), "sshAgent" | "fido2Agent") {
        let previous = crate::ssh::load_credential(&input.id)?;
        crate::ssh::delete_credential(&input.id)?;
        if let Err(error) = crate::bookmark::delete(&input.id) {
            restore_credential(&input.id, previous.as_deref());
            return Err(error);
        }
        if let Err(error) = crate::bookmark::delete_certificate(&input.id) {
            restore_credential(&input.id, previous.as_deref());
            crate::bookmark::restore(&input.id, previous_bookmark.as_deref());
            return Err(error);
        }
        return match state.db.save_connection(&input, None).await {
            Ok(saved) => Ok(saved),
            Err(error) => {
                restore_credential(&input.id, previous.as_deref());
                crate::bookmark::restore(&input.id, previous_bookmark.as_deref());
                crate::bookmark::restore_certificate(
                    &input.id,
                    previous_certificate_bookmark.as_deref(),
                );
                Err(error)
            }
        };
    }
    let secret = input
        .credential
        .as_deref()
        .filter(|value| !value.is_empty());
    let auth_changed = existing
        .as_ref()
        .is_some_and(|profile| profile.auth_type != input.auth_type);
    let previous = if secret.is_some() || auth_changed {
        crate::ssh::load_credential(&input.id)?
    } else {
        None
    };
    if auth_changed && secret.is_none() {
        crate::ssh::delete_credential(&input.id)?;
    }
    let credential_ref = if let Some(secret) = secret {
        match crate::ssh::save_credential(&input.id, secret) {
            Ok(reference) => Some(reference),
            Err(error) => return Err(error),
        }
    } else {
        None
    };
    let bookmark_unchanged = previous_bookmark.is_some()
        && existing.as_ref().is_some_and(|profile| {
            matches!(profile.auth_type.as_str(), "privateKey" | "sshCertificate")
                && profile.private_key_path == input.private_key_path
        });
    let bookmark_result = if bookmark_unchanged {
        Ok(())
    } else if matches!(input.auth_type.as_str(), "privateKey" | "sshCertificate") {
        crate::bookmark::save(
            &input.id,
            std::path::Path::new(input.private_key_path.as_deref().unwrap_or_default()),
        )
    } else {
        crate::bookmark::delete(&input.id)
    };
    if let Err(error) = bookmark_result {
        if secret.is_some() || auth_changed {
            restore_credential(&input.id, previous.as_deref());
        }
        crate::bookmark::restore(&input.id, previous_bookmark.as_deref());
        return Err(error);
    }
    let certificate_unchanged = previous_certificate_bookmark.is_some()
        && existing.as_ref().is_some_and(|profile| {
            profile.auth_type == "sshCertificate"
                && profile.certificate_path == input.certificate_path
        });
    let certificate_result = if certificate_unchanged {
        Ok(())
    } else if input.auth_type == "sshCertificate" {
        let path = std::path::Path::new(input.certificate_path.as_deref().unwrap_or_default());
        crate::certificate::inspect(path)
            .and_then(|_| crate::bookmark::save_certificate(&input.id, path))
    } else {
        crate::bookmark::delete_certificate(&input.id)
    };
    if let Err(error) = certificate_result {
        if secret.is_some() || auth_changed {
            restore_credential(&input.id, previous.as_deref());
        }
        crate::bookmark::restore(&input.id, previous_bookmark.as_deref());
        crate::bookmark::restore_certificate(&input.id, previous_certificate_bookmark.as_deref());
        return Err(error);
    }
    let saved = match state
        .db
        .save_connection(&input, credential_ref.as_deref())
        .await
    {
        Ok(saved) => saved,
        Err(error) => {
            if secret.is_some() || auth_changed {
                restore_credential(&input.id, previous.as_deref());
            }
            crate::bookmark::restore(&input.id, previous_bookmark.as_deref());
            crate::bookmark::restore_certificate(
                &input.id,
                previous_certificate_bookmark.as_deref(),
            );
            return Err(error);
        }
    };
    Ok(saved)
}

fn restore_credential(id: &str, previous: Option<&str>) {
    if let Some(previous) = previous {
        let _ = crate::ssh::save_credential(id, previous);
    } else {
        let _ = crate::ssh::delete_credential(id);
    }
}

fn duplicate_input(
    source: ConnectionProfile,
    new_id: String,
    new_name: String,
) -> AppResult<SaveConnectionInput> {
    if new_id.trim().is_empty() || new_id == source.id {
        return Err(AppError::Validation("复制连接的新 ID 无效".into()));
    }
    if new_name.trim().is_empty() {
        return Err(AppError::Validation("复制连接的新名称无效".into()));
    }
    Ok(SaveConnectionInput {
        id: new_id,
        folder_id: source.folder_id,
        protocol: source.protocol,
        name: new_name,
        host: source.host,
        port: source.port,
        username: source.username,
        auth_type: source.auth_type,
        private_key_path: source.private_key_path,
        certificate_path: source.certificate_path,
        host_key_policy: source.host_key_policy,
        note: source.note,
        tags: source.tags,
        encoding: source.encoding,
        startup_command: source.startup_command,
        proxy_id: source.proxy_id,
        environment: source.environment,
        credential: None,
    })
}
#[tauri::command]
pub async fn connection_duplicate(
    state: State<'_, AppState>,
    id: String,
    new_id: String,
    new_name: String,
) -> AppResult<ConnectionProfile> {
    let source = state.db.get_connection(&id).await?;
    let has_credential = source.has_credential;
    let input = duplicate_input(source, new_id.clone(), new_name)?;
    crate::db::validate_connection(&input)?;
    if state.db.connection_id_exists(&new_id).await? {
        return Err(AppError::Validation("复制连接的新 ID 已存在".into()));
    }
    let saved = state
        .db
        .insert_connection(&input, None)
        .await
        .map_err(|error| match error {
            AppError::Storage(message) if message.contains("UNIQUE constraint failed") => {
                AppError::Validation("复制连接的新 ID 已存在".into())
            }
            other => other,
        })?;
    if let Err(error) = crate::bookmark::copy(&id, &new_id) {
        let _ = state.db.remove_inserted_connection(&new_id).await;
        return Err(error);
    }
    if let Err(error) = crate::bookmark::copy_certificate(&id, &new_id) {
        let _ = crate::bookmark::delete(&new_id);
        let _ = state.db.remove_inserted_connection(&new_id).await;
        return Err(error);
    }
    let source_rdp_options = if input.protocol == "rdp" {
        match state
            .db
            .load_named_state::<RdpConnectionOptions>(&format!("cnshell.rdp.{id}"))
            .await
        {
            Ok(options) => options,
            Err(error) => {
                let _ = crate::bookmark::delete(&new_id);
                let _ = crate::bookmark::delete_certificate(&new_id);
                let _ = state.db.remove_inserted_connection(&new_id).await;
                return Err(error);
            }
        }
    } else {
        None
    };
    if let Some(mut options) = source_rdp_options {
        options.connection_id = new_id.clone();
        if let Err(error) = crate::bookmark::copy_rdp_drive(&id, &new_id) {
            let _ = crate::bookmark::delete(&new_id);
            let _ = crate::bookmark::delete_certificate(&new_id);
            let _ = state.db.remove_inserted_connection(&new_id).await;
            return Err(error);
        }
        let serialized = match serde_json::to_value(&options) {
            Ok(value) => value,
            Err(error) => {
                let _ = crate::bookmark::delete(&new_id);
                let _ = crate::bookmark::delete_certificate(&new_id);
                let _ = crate::bookmark::delete_rdp_drive(&new_id);
                let _ = state.db.remove_inserted_connection(&new_id).await;
                return Err(AppError::Internal(error.to_string()));
            }
        };
        if let Err(error) = state
            .db
            .save_named_state(&format!("cnshell.rdp.{new_id}"), &serialized)
            .await
        {
            let _ = crate::bookmark::delete(&new_id);
            let _ = crate::bookmark::delete_certificate(&new_id);
            let _ = crate::bookmark::delete_rdp_drive(&new_id);
            let _ = state.db.remove_inserted_connection(&new_id).await;
            return Err(error);
        }
    }
    if !has_credential {
        return Ok(saved);
    }
    let secret = match crate::ssh::load_credential(&id) {
        Ok(secret) => secret,
        Err(error) => {
            let _ = crate::bookmark::delete(&new_id);
            let _ = crate::bookmark::delete_certificate(&new_id);
            let _ = crate::bookmark::delete_rdp_drive(&new_id);
            let _ = state.db.remove_inserted_connection(&new_id).await;
            return Err(error);
        }
    };
    let Some(secret) = secret else {
        return Ok(saved);
    };
    let reference = match crate::ssh::save_credential(&new_id, &secret) {
        Ok(reference) => reference,
        Err(error) => {
            let _ = crate::bookmark::delete(&new_id);
            let _ = crate::bookmark::delete_certificate(&new_id);
            let _ = crate::bookmark::delete_rdp_drive(&new_id);
            let _ = state.db.remove_inserted_connection(&new_id).await;
            return Err(error);
        }
    };
    match state
        .db
        .set_connection_credential_ref(&new_id, &reference)
        .await
    {
        Ok(saved) => Ok(saved),
        Err(error) => {
            let _ = crate::ssh::delete_credential(&new_id);
            let _ = crate::bookmark::delete(&new_id);
            let _ = crate::bookmark::delete_certificate(&new_id);
            let _ = crate::bookmark::delete_rdp_drive(&new_id);
            let _ = state.db.remove_inserted_connection(&new_id).await;
            Err(error)
        }
    }
}

#[tauri::command]
pub async fn connection_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::backup::snapshot(&state.db, "删除连接前").await?;
    state.sessions.invalidate_transport(&id);
    state.db.delete_connection(&id).await
}
#[tauri::command]
pub async fn connection_restore(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.db.restore_connection(&id).await
}
#[tauri::command]
pub async fn connection_purge(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.sessions.invalidate_transport(&id);
    let previous = crate::ssh::load_credential(&id)?;
    let previous_bookmark = crate::bookmark::load(&id)?;
    let previous_certificate_bookmark = crate::bookmark::load_certificate(&id)?;
    let previous_rdp_drive_bookmark = crate::bookmark::load_rdp_drive(&id)?;
    crate::ssh::delete_credential(&id)?;
    if let Err(error) = crate::bookmark::delete(&id) {
        restore_credential(&id, previous.as_deref());
        return Err(error);
    }
    if let Err(error) = crate::bookmark::delete_certificate(&id) {
        restore_credential(&id, previous.as_deref());
        crate::bookmark::restore(&id, previous_bookmark.as_deref());
        return Err(error);
    }
    if let Err(error) = crate::bookmark::delete_rdp_drive(&id) {
        restore_credential(&id, previous.as_deref());
        crate::bookmark::restore(&id, previous_bookmark.as_deref());
        crate::bookmark::restore_certificate(&id, previous_certificate_bookmark.as_deref());
        crate::bookmark::restore_rdp_drive(&id, previous_rdp_drive_bookmark.as_deref());
        return Err(error);
    }
    match state.db.purge_connection(&id).await {
        Ok(()) => Ok(()),
        Err(error) => {
            restore_credential(&id, previous.as_deref());
            crate::bookmark::restore(&id, previous_bookmark.as_deref());
            crate::bookmark::restore_certificate(&id, previous_certificate_bookmark.as_deref());
            crate::bookmark::restore_rdp_drive(&id, previous_rdp_drive_bookmark.as_deref());
            Err(error)
        }
    }
}

#[tauri::command]
pub async fn connection_test_start(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<BackgroundTask> {
    let profile = state.db.get_connection(&id).await?;
    let db = state.db.clone();
    Ok(state
        .tasks
        .spawn(app, "connectionDiagnostic", move |_| async move {
            serde_json::to_value(crate::ssh::diagnose(&db, &profile).await)
                .map_err(|error| AppError::Internal(error.to_string()))
        }))
}

#[tauri::command]
pub async fn connection_trust_host(
    state: State<'_, AppState>,
    id: String,
    fingerprint: String,
    algorithm: String,
) -> AppResult<()> {
    let profile = state.db.get_connection(&id).await?;
    state.sessions.invalidate_transport(&id);
    state
        .db
        .trust_host(&profile.host, profile.port, &algorithm, &fingerprint)
        .await
}

#[tauri::command]
pub async fn openssh_import(path: String) -> AppResult<Vec<OpenSshHost>> {
    crate::openssh::import_config(std::path::Path::new(&path))
}

#[tauri::command]
pub async fn openssh_generate_key(path: String, comment: String) -> AppResult<GeneratedSshKey> {
    crate::openssh::generate_key(std::path::Path::new(&path), &comment)
}

#[tauri::command]
pub async fn openssh_deploy_key(
    state: State<'_, AppState>,
    connection_id: String,
    public_key: String,
) -> AppResult<()> {
    let profile = state.db.get_connection(&connection_id).await?;
    if profile.protocol != "ssh" {
        return Err(AppError::Validation("只能向 SSH 连接部署公钥".into()));
    }
    crate::openssh::deploy_public_key(&state.db, &profile, &public_key).await
}

#[tauri::command]
pub fn protocol_capabilities() -> Vec<ProtocolCapability> {
    crate::protocols::capabilities()
}

#[tauri::command]
pub fn platform_capabilities() -> crate::models::PlatformCapabilities {
    crate::platform::capabilities()
}

#[tauri::command]
pub async fn protocol_options_get(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<ConnectionProtocolOptions> {
    state.db.get_connection(&connection_id).await?;
    Ok(state
        .db
        .load_named_state(&format!("cnshell.protocol.{connection_id}"))
        .await?
        .unwrap_or(ConnectionProtocolOptions {
            connection_id,
            agent_forwarding: false,
            x11_enabled: false,
            mosh_enabled: false,
            mosh_port_start: crate::mosh::default_ports().0,
            mosh_port_end: crate::mosh::default_ports().1,
        }))
}

#[tauri::command]
pub async fn protocol_options_save(
    state: State<'_, AppState>,
    options: ConnectionProtocolOptions,
) -> AppResult<ConnectionProtocolOptions> {
    let profile = state.db.get_connection(&options.connection_id).await?;
    if profile.protocol != "ssh" {
        return Err(AppError::Validation("协议选项仅支持 SSH 连接".into()));
    }
    crate::protocols::validate_options(
        options.agent_forwarding,
        options.x11_enabled,
        options.mosh_enabled,
        options.mosh_port_start,
        options.mosh_port_end,
    )?;
    state
        .db
        .save_named_state(
            &format!("cnshell.protocol.{}", options.connection_id),
            &serde_json::to_value(&options)
                .map_err(|error| AppError::Internal(error.to_string()))?,
        )
        .await?;
    Ok(options)
}

#[tauri::command]
pub async fn serial_device_list() -> AppResult<Vec<SerialDeviceInfo>> {
    tokio::task::spawn_blocking(crate::serial::devices)
        .await
        .map_err(|error| AppError::Internal(format!("串口枚举任务失败：{error}")))?
}

#[tauri::command]
pub async fn serial_options_get(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<SerialConnectionOptions> {
    let profile = state.db.get_connection(&connection_id).await?;
    if profile.protocol != "serial" {
        return Err(AppError::Validation("该连接不是 Serial 类型".into()));
    }
    serial_options_for_profile(&state.db, &profile).await
}

#[tauri::command]
pub async fn serial_options_save(
    state: State<'_, AppState>,
    options: SerialConnectionOptions,
) -> AppResult<SerialConnectionOptions> {
    crate::serial::validate_options(&options)?;
    let profile = state.db.get_connection(&options.connection_id).await?;
    if profile.protocol != "serial" {
        return Err(AppError::Validation("该连接不是 Serial 类型".into()));
    }
    let environment = crate::serial::environment_with_options(&profile.environment, &options)?;
    state
        .db
        .set_connection_environment(&options.connection_id, &environment)
        .await?;
    state
        .db
        .delete_named_state(&format!("cnshell.serial.{}", options.connection_id))
        .await?;
    Ok(options)
}

#[tauri::command]
pub fn serial_transfer_start(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    protocol: String,
    direction: String,
    paths: Vec<String>,
) -> AppResult<SerialTransferEvent> {
    state
        .serial
        .transfer_start(app, &session_id, &protocol, &direction, paths)
}

#[tauri::command]
pub fn serial_transfer_cancel(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<SerialTransferEvent> {
    state.serial.transfer_cancel(&app, &id)
}

async fn serial_options_for_profile(
    db: &crate::db::Database,
    profile: &ConnectionProfile,
) -> AppResult<SerialConnectionOptions> {
    if crate::serial::has_persisted_options(profile) {
        return crate::serial::options_from_profile(profile);
    }
    let legacy_key = format!("cnshell.serial.{}", profile.id);
    if let Some(mut options) = db
        .load_named_state::<SerialConnectionOptions>(&legacy_key)
        .await?
    {
        options.connection_id = profile.id.clone();
        let environment = crate::serial::environment_with_options(&profile.environment, &options)?;
        db.set_connection_environment(&profile.id, &environment)
            .await?;
        db.delete_named_state(&legacy_key).await?;
        return Ok(options);
    }
    Ok(crate::serial::default_options(profile.id.clone()))
}

#[tauri::command]
pub fn automation_validate(plan: AutomationPlan) -> AppResult<AutomationPlan> {
    crate::automation::validate(&plan)?;
    Ok(plan)
}

#[tauri::command]
pub async fn automation_start(
    app: AppHandle,
    state: State<'_, AppState>,
    plan: AutomationPlan,
) -> AppResult<BackgroundTask> {
    crate::automation::validate(&plan)?;
    let db = state.db.clone();
    Ok(state
        .tasks
        .spawn(app, "automation", move |cancelled| async move {
            serde_json::to_value(
                crate::automation::run_recorded(db, plan, cancelled, "manual", None).await?,
            )
            .map_err(|error| AppError::Internal(error.to_string()))
        }))
}

#[tauri::command]
pub async fn automation_run_list(
    state: State<'_, AppState>,
) -> AppResult<Vec<AutomationRunRecord>> {
    state.db.automation_runs().await
}

#[tauri::command]
pub async fn automation_run_clear(state: State<'_, AppState>) -> AppResult<()> {
    state.db.clear_automation_runs().await
}

#[tauri::command]
pub async fn automation_schedule_list(
    state: State<'_, AppState>,
) -> AppResult<Vec<AutomationSchedule>> {
    Ok(state
        .db
        .load_named_state(crate::automation::schedules_key())
        .await?
        .unwrap_or_default())
}

#[tauri::command]
pub async fn automation_schedule_save(
    state: State<'_, AppState>,
    schedule: AutomationSchedule,
) -> AppResult<AutomationSchedule> {
    let mut schedules: Vec<AutomationSchedule> = state
        .db
        .load_named_state(crate::automation::schedules_key())
        .await?
        .unwrap_or_default();
    let existing = schedules
        .iter()
        .find(|item| item.id == schedule.id)
        .cloned();
    let schedule = crate::automation::prepare_schedule_for_save(
        schedule,
        existing.as_ref(),
        chrono::Utc::now(),
    )?;
    if let Some(existing) = schedules.iter_mut().find(|item| item.id == schedule.id) {
        *existing = schedule.clone();
    } else {
        schedules.push(schedule.clone());
    }
    state
        .db
        .save_named_state(
            crate::automation::schedules_key(),
            &serde_json::to_value(&schedules)
                .map_err(|error| AppError::Internal(error.to_string()))?,
        )
        .await?;
    Ok(schedule)
}

#[tauri::command]
pub async fn automation_schedule_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let mut schedules: Vec<AutomationSchedule> = state
        .db
        .load_named_state(crate::automation::schedules_key())
        .await?
        .unwrap_or_default();
    schedules.retain(|item: &AutomationSchedule| item.id != id);
    state
        .db
        .save_named_state(
            crate::automation::schedules_key(),
            &serde_json::to_value(&schedules)
                .map_err(|error| AppError::Internal(error.to_string()))?,
        )
        .await
}

#[tauri::command]
pub async fn automation_schedule_run_now(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<BackgroundTask> {
    let schedules: Vec<AutomationSchedule> = state
        .db
        .load_named_state(crate::automation::schedules_key())
        .await?
        .unwrap_or_default();
    let schedule = schedules
        .into_iter()
        .find(|item| item.id == id)
        .ok_or_else(|| AppError::NotFound(format!("定时任务 {id}")))?;
    let schedule_id = schedule.id;
    let plan = schedule.plan;
    crate::automation::validate(&plan)?;
    let db = state.db.clone();
    Ok(state
        .tasks
        .spawn(app, "automation-scheduled", move |cancelled| async move {
            serde_json::to_value(
                crate::automation::run_recorded(
                    db,
                    plan,
                    cancelled,
                    "scheduleManual",
                    Some(schedule_id),
                )
                .await?,
            )
            .map_err(|error| AppError::Internal(error.to_string()))
        }))
}

#[tauri::command]
pub fn automation_python_preview(
    request: PythonAutomationRequest,
) -> AppResult<PythonAutomationPreview> {
    crate::python_automation::compile(&request)
}

#[tauri::command]
pub async fn automation_python_start(
    app: AppHandle,
    state: State<'_, AppState>,
    request: PythonAutomationRequest,
) -> AppResult<BackgroundTask> {
    let preview = crate::python_automation::compile(&request)?;
    let plan = crate::python_automation::plan(&request, preview);
    crate::automation::validate(&plan)?;
    state.db.get_connection(&plan.connection_id).await?;
    let db = state.db.clone();
    Ok(state
        .tasks
        .spawn(app, "automation-python", move |cancelled| async move {
            serde_json::to_value(
                crate::automation::run_recorded(db, plan, cancelled, "python", None).await?,
            )
            .map_err(|error| AppError::Internal(error.to_string()))
        }))
}

#[tauri::command]
pub async fn sync_write(
    state: State<'_, AppState>,
    folder: String,
    passphrase: String,
    options: SyncOptions,
) -> AppResult<SyncResult> {
    crate::backup::sync_write(&state.db, &folder, &passphrase, &options).await
}

#[tauri::command]
pub async fn sync_read(
    state: State<'_, AppState>,
    folder: String,
    passphrase: String,
) -> AppResult<SyncResult> {
    crate::backup::sync_read(&state.db, &folder, &passphrase).await
}

#[tauri::command]
pub async fn webdav_profile_list(state: State<'_, AppState>) -> AppResult<Vec<WebDavProfile>> {
    crate::webdav::profiles(&state.db).await
}

#[tauri::command]
pub async fn webdav_profile_save(
    state: State<'_, AppState>,
    input: SaveWebDavProfileInput,
) -> AppResult<WebDavProfile> {
    crate::webdav::save_profile(&state.db, input).await
}

#[tauri::command]
pub async fn webdav_profile_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::webdav::delete_profile(&state.db, &id).await
}

#[tauri::command]
pub async fn webdav_sync_write_start(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    passphrase: String,
    options: SyncOptions,
) -> AppResult<BackgroundTask> {
    if passphrase.len() < 8 {
        return Err(AppError::Validation("同步口令至少需要 8 位".into()));
    }
    let db = state.db.clone();
    let progress_app = app.clone();
    Ok(state
        .tasks
        .spawn(app, "webdav-sync-write", move |cancelled| async move {
            let passphrase = zeroize::Zeroizing::new(passphrase);
            serde_json::to_value(
                crate::webdav::write(
                    &progress_app,
                    &db,
                    &profile_id,
                    passphrase.as_str(),
                    &options,
                    cancelled,
                )
                .await?,
            )
            .map_err(|error| AppError::Internal(error.to_string()))
        }))
}

#[tauri::command]
pub async fn webdav_sync_read_start(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    passphrase: String,
) -> AppResult<BackgroundTask> {
    if passphrase.len() < 8 {
        return Err(AppError::Validation("同步口令至少需要 8 位".into()));
    }
    let db = state.db.clone();
    let progress_app = app.clone();
    Ok(state
        .tasks
        .spawn(app, "webdav-sync-read", move |cancelled| async move {
            let passphrase = zeroize::Zeroizing::new(passphrase);
            serde_json::to_value(
                crate::webdav::read(
                    &progress_app,
                    &db,
                    &profile_id,
                    passphrase.as_str(),
                    cancelled,
                )
                .await?,
            )
            .map_err(|error| AppError::Internal(error.to_string()))
        }))
}

#[tauri::command]
pub async fn ai_provider_list(state: State<'_, AppState>) -> AppResult<Vec<AiProviderProfile>> {
    crate::ai::providers(&state.db).await
}

#[tauri::command]
pub async fn ai_provider_save(
    state: State<'_, AppState>,
    input: SaveAiProviderInput,
) -> AppResult<AiProviderProfile> {
    crate::ai::save_provider(&state.db, input).await
}

#[tauri::command]
pub async fn ai_provider_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::ai::delete_provider(&state.db, &id).await
}

#[tauri::command]
pub async fn ai_preview(
    state: State<'_, AppState>,
    input: AiPreviewInput,
) -> AppResult<AiRequestPreview> {
    state.ai.preview(&state.db, input).await
}

#[tauri::command]
pub async fn ai_execute(
    app: AppHandle,
    state: State<'_, AppState>,
    request_id: String,
) -> AppResult<BackgroundTask> {
    let request = state.ai.take(&request_id)?;
    Ok(state
        .tasks
        .spawn(app, "ai-assistant", move |cancelled| async move {
            serde_json::to_value(crate::ai::execute(request_id, request, cancelled).await?)
                .map_err(|error| AppError::Internal(error.to_string()))
        }))
}

#[tauri::command]
pub async fn plugin_manifest_inspect(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<PluginPermissionReport> {
    crate::plugin::inspect_verified(&state.db, &path).await
}

#[tauri::command]
pub async fn plugin_list(state: State<'_, AppState>) -> AppResult<Vec<PluginInstallRecord>> {
    crate::plugin::list_installed(&state.db).await
}

#[tauri::command]
pub async fn plugin_audit_list(state: State<'_, AppState>) -> AppResult<Vec<PluginAuditEvent>> {
    crate::plugin::list_audit(&state.db).await
}

#[tauri::command]
pub async fn plugin_publisher_list(
    state: State<'_, AppState>,
) -> AppResult<Vec<PluginPublisherRoot>> {
    crate::plugin::list_publishers(&state.db).await
}

#[tauri::command]
pub async fn plugin_publisher_import(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<PluginPublisherRoot> {
    crate::plugin::import_publisher(&state.db, &path).await
}

#[tauri::command]
pub async fn plugin_publisher_revoke(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::plugin::revoke_publisher(&state.db, &id).await
}

#[tauri::command]
pub async fn plugin_register(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<PluginInstallRecord> {
    crate::plugin::register(&state.db, &path).await
}

#[tauri::command]
pub async fn plugin_disable(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::plugin::disable(&state.db, &id).await
}

#[tauri::command]
pub async fn plugin_enable(
    state: State<'_, AppState>,
    input: PluginEnableInput,
) -> AppResult<PluginInstallRecord> {
    crate::plugin::enable(&state.db, input).await
}

#[tauri::command]
pub async fn plugin_run(
    state: State<'_, AppState>,
    input: PluginRunInput,
) -> AppResult<PluginRunResult> {
    crate::plugin::run(&state.plugins, &state.db, input).await
}

#[tauri::command]
pub async fn plugin_credential_proxy_approve(
    app: AppHandle,
    state: State<'_, AppState>,
    request_id: String,
) -> AppResult<BackgroundTask> {
    let request = state.plugins.take_proxy_request(&request_id)?;
    let profile = match crate::plugin::validate_proxy_approval(&state.db, &request).await {
        Ok(profile) => profile,
        Err(error) => {
            let _ = crate::plugin::audit_proxy_decision(&state.db, &request, false).await;
            return Err(error);
        }
    };
    crate::plugin::audit_proxy_decision(&state.db, &request, true).await?;
    let db = state.db.clone();
    Ok(state
        .tasks
        .spawn(app, "pluginCredentialProxy", move |_| async move {
            serde_json::to_value(crate::ssh::diagnose(&db, &profile).await)
                .map_err(|error| AppError::Internal(error.to_string()))
        }))
}

#[tauri::command]
pub async fn plugin_credential_proxy_reject(
    state: State<'_, AppState>,
    request_id: String,
) -> AppResult<()> {
    let request = state.plugins.reject_proxy_request(&request_id)?;
    crate::plugin::audit_proxy_decision(&state.db, &request, false).await
}

#[tauri::command]
pub async fn plugin_terminal_input_approve(
    state: State<'_, AppState>,
    request_id: String,
) -> AppResult<()> {
    let request = state.plugins.take_terminal_input_request(&request_id)?;
    if let Err(error) = crate::plugin::validate_terminal_input_approval(&state.db, &request).await {
        let _ = crate::plugin::audit_terminal_input_decision(&state.db, &request, false).await;
        return Err(error);
    }
    route_terminal_input(&state, request.session_id.clone(), request.data.clone()).await?;
    crate::plugin::audit_terminal_input_decision(&state.db, &request, true).await
}

#[tauri::command]
pub async fn plugin_terminal_input_reject(
    state: State<'_, AppState>,
    request_id: String,
) -> AppResult<()> {
    let request = state.plugins.take_terminal_input_request(&request_id)?;
    crate::plugin::audit_terminal_input_decision(&state.db, &request, false).await
}

#[tauri::command]
pub async fn plugin_remove(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::plugin::remove(&state.db, &id).await
}

#[tauri::command]
pub async fn plugin_audit_export(state: State<'_, AppState>, path: String) -> AppResult<usize> {
    crate::plugin::export_audit(&state.db, &path).await
}

#[tauri::command]
pub async fn team_workspace_list(state: State<'_, AppState>) -> AppResult<Vec<TeamWorkspace>> {
    crate::team::list_workspaces(&state.db).await
}

#[tauri::command]
pub async fn team_workspace_create(
    state: State<'_, AppState>,
    input: CreateTeamWorkspaceInput,
) -> AppResult<TeamWorkspace> {
    crate::team::create_workspace(&state.db, input).await
}

#[tauri::command]
pub async fn team_workspace_export(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
) -> AppResult<()> {
    crate::team::export_workspace(&state.db, &workspace_id, &path).await
}

#[tauri::command]
pub async fn team_member_list(
    state: State<'_, AppState>,
    workspace_id: String,
) -> AppResult<Vec<TeamMember>> {
    crate::team::list_members(&state.db, &workspace_id).await
}

#[tauri::command]
pub async fn team_member_save(
    state: State<'_, AppState>,
    input: SaveTeamMemberInput,
) -> AppResult<TeamMember> {
    crate::team::save_member(&state.db, input).await
}

#[tauri::command]
pub async fn team_member_remove(
    state: State<'_, AppState>,
    workspace_id: String,
    member_id: String,
) -> AppResult<()> {
    crate::team::remove_member(&state.db, &workspace_id, &member_id).await
}

#[tauri::command]
pub async fn team_permission_report(
    state: State<'_, AppState>,
    workspace_id: String,
) -> AppResult<TeamPermissionReport> {
    crate::team::permission_report(&state.db, &workspace_id).await
}

#[tauri::command]
pub async fn team_audit_list(
    state: State<'_, AppState>,
    workspace_id: String,
) -> AppResult<Vec<TeamAuditEvent>> {
    crate::team::list_audit(&state.db, &workspace_id).await
}

#[tauri::command]
pub async fn team_audit_export(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
) -> AppResult<usize> {
    crate::team::export_audit(&state.db, &workspace_id, &path).await
}

#[tauri::command]
pub async fn team_device_list(
    state: State<'_, AppState>,
    workspace_id: String,
) -> AppResult<Vec<TeamDevice>> {
    crate::team_share::list_devices(&state.db, &workspace_id).await
}

#[tauri::command]
pub async fn team_device_ensure(
    state: State<'_, AppState>,
    workspace_id: String,
    name: String,
) -> AppResult<TeamDevice> {
    crate::team_share::ensure_local_device(&state.db, &workspace_id, &name).await
}

#[tauri::command]
pub async fn team_device_export(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
) -> AppResult<()> {
    crate::team_share::export_local_device(&state.db, &workspace_id, &path).await
}

#[tauri::command]
pub async fn team_device_import(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
) -> AppResult<TeamDevice> {
    crate::team_share::import_device(&state.db, &workspace_id, &path).await
}

#[tauri::command]
pub async fn team_device_revoke(
    state: State<'_, AppState>,
    workspace_id: String,
    device_id: String,
) -> AppResult<()> {
    crate::team_share::revoke_device(&state.db, &workspace_id, &device_id).await
}

#[tauri::command]
pub async fn team_share_export(
    state: State<'_, AppState>,
    input: TeamShareExportInput,
) -> AppResult<()> {
    crate::team_share::export_share(&state.db, input).await
}

#[tauri::command]
pub async fn team_share_preview(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<TeamSharePreview> {
    crate::team_share::preview_share(&state.db, &state.team_shares, &path).await
}

#[tauri::command]
pub async fn team_share_apply(
    state: State<'_, AppState>,
    request_id: String,
) -> AppResult<ConnectionProfile> {
    crate::team_share::apply_share(&state.db, &state.team_shares, &request_id).await
}

#[tauri::command]
pub async fn team_relay_profile_list(
    state: State<'_, AppState>,
) -> AppResult<Vec<TeamRelayProfile>> {
    crate::team_relay::profiles(&state.db).await
}

#[tauri::command]
pub async fn team_relay_profile_save(
    state: State<'_, AppState>,
    input: SaveTeamRelayProfileInput,
) -> AppResult<TeamRelayProfile> {
    crate::team_relay::save_profile(&state.db, input).await
}

#[tauri::command]
pub async fn team_relay_profile_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::team_relay::delete_profile(&state.db, &id).await
}

#[tauri::command]
pub async fn team_relay_account_register(
    state: State<'_, AppState>,
    input: TeamRelayAccountInput,
) -> AppResult<TeamRelayAccountRegistration> {
    crate::team_relay::register_account(&state.db, input).await
}

#[tauri::command]
pub async fn team_relay_account_login(
    state: State<'_, AppState>,
    input: TeamRelayAccountInput,
) -> AppResult<TeamRelayProfile> {
    crate::team_relay::login_account(&state.db, input).await
}

#[tauri::command]
pub async fn team_relay_account_verify_email(
    state: State<'_, AppState>,
    input: VerifyTeamRelayAccountInput,
) -> AppResult<TeamRelayProfile> {
    crate::team_relay::verify_account_email(&state.db, input).await
}

#[tauri::command]
pub async fn team_relay_account_resend_verification(
    state: State<'_, AppState>,
    input: ResendTeamRelayVerificationInput,
) -> AppResult<()> {
    crate::team_relay::resend_account_verification(&state.db, input).await
}

#[tauri::command]
pub async fn team_relay_account_logout(
    state: State<'_, AppState>,
    profile_id: String,
) -> AppResult<()> {
    crate::team_relay::logout_account(&state.db, &profile_id).await
}

#[tauri::command]
pub async fn team_relay_binding_list(
    state: State<'_, AppState>,
) -> AppResult<Vec<TeamRelayWorkspaceBinding>> {
    crate::team_relay::bindings(&state.db).await
}

#[tauri::command]
pub async fn team_relay_workspace_publish(
    state: State<'_, AppState>,
    workspace_id: String,
    profile_id: String,
) -> AppResult<TeamRelayWorkspaceBinding> {
    crate::team_relay::publish_workspace(&state.db, &workspace_id, &profile_id).await
}

#[tauri::command]
pub async fn team_relay_workspace_sync(
    state: State<'_, AppState>,
    workspace_id: String,
) -> AppResult<TeamWorkspace> {
    crate::team_relay::sync_workspace(&state.db, &workspace_id).await
}

#[tauri::command]
pub async fn team_relay_invitation_create(
    state: State<'_, AppState>,
    input: CreateTeamRelayInvitationInput,
) -> AppResult<TeamRelayInvitation> {
    crate::team_relay::create_invitation(&state.db, input).await
}

#[tauri::command]
pub async fn team_relay_invitation_accept(
    state: State<'_, AppState>,
    input: AcceptTeamRelayInvitationInput,
) -> AppResult<TeamWorkspace> {
    crate::team_relay::accept_invitation(&state.db, input).await
}

#[tauri::command]
pub async fn team_relay_member_update(
    state: State<'_, AppState>,
    input: UpdateTeamRelayMemberInput,
) -> AppResult<TeamWorkspace> {
    crate::team_relay::update_member(&state.db, input).await
}

#[tauri::command]
pub async fn team_relay_device_revoke(
    state: State<'_, AppState>,
    workspace_id: String,
    device_id: String,
) -> AppResult<TeamWorkspace> {
    crate::team_relay::revoke_device(&state.db, &workspace_id, &device_id).await
}

#[tauri::command]
pub fn team_relay_terminal_session_list(
    state: State<'_, AppState>,
) -> Vec<TeamRelayTerminalSession> {
    state.relay_terminal.list()
}

#[tauri::command]
pub async fn team_relay_terminal_room_start(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: String,
    session_id: String,
) -> AppResult<TeamRelayTerminalSession> {
    state.sessions.get(&session_id)?;
    let room = state
        .collaboration
        .start(&state.db, &workspace_id, &session_id)
        .await?;
    let context = match crate::team_relay::terminal_create_room(&state.db, &room).await {
        Ok(context) => context,
        Err(error) => {
            let _ = state.collaboration.close(&state.db, &room.id).await;
            return Err(error);
        }
    };
    let connected = state.relay_terminal.connect(
        app.clone(),
        state.db.clone(),
        state.collaboration.clone(),
        state.sessions.clone(),
        crate::team_relay_terminal::ConnectRoomInput {
            room_id: room.id.clone(),
            workspace_id: room.workspace_id.clone(),
            mode: "host".into(),
            terminal_session_id: Some(session_id),
            local_member_id: context.member_id,
            local_device_id: context.device_id,
            after_sequence: 0,
            participants: room.participants.clone(),
            control_lease: room.control_lease.clone(),
        },
    );
    let connected = match connected {
        Ok(connected) => connected,
        Err(error) => {
            let _ =
                crate::team_relay::terminal_close_room(&state.db, &workspace_id, &room.id).await;
            let _ = state.collaboration.close(&state.db, &room.id).await;
            return Err(error);
        }
    };
    if let Err(error) = crate::team::record_local_audit(
        &state.db,
        &workspace_id,
        "relay-terminal-room-started",
        "terminalRoom",
        &room.id,
    )
    .await
    {
        let _ = state.relay_terminal.close(&room.id);
        let _ = crate::team_relay::terminal_close_room(&state.db, &workspace_id, &room.id).await;
        let _ = state.collaboration.close(&state.db, &room.id).await;
        return Err(error);
    }
    Ok(connected)
}

#[tauri::command]
pub async fn team_relay_terminal_room_invite(
    state: State<'_, AppState>,
    room_id: String,
    device_ids: Vec<String>,
) -> AppResult<Vec<TeamTerminalInvitation>> {
    let unique = device_ids
        .into_iter()
        .collect::<std::collections::HashSet<_>>();
    if unique.is_empty() || unique.len() > 63 {
        return Err(AppError::Validation(
            "在线团队终端每次必须选择 1 至 63 台接收设备".into(),
        ));
    }
    let mut invitations = Vec::with_capacity(unique.len());
    for device_id in unique {
        let invitation = state
            .collaboration
            .create_invitation(&state.db, &room_id, &device_id)
            .await?;
        crate::team_relay::terminal_route_invitation(&state.db, &invitation).await?;
        invitations.push(invitation);
    }
    let room = state.collaboration.status(&room_id)?;
    crate::team::record_local_audit(
        &state.db,
        &room.workspace_id,
        "relay-terminal-invitations-routed",
        "terminalRoom",
        &room_id,
    )
    .await?;
    Ok(invitations)
}

#[tauri::command]
pub async fn team_relay_terminal_invitation_list(
    state: State<'_, AppState>,
    workspace_id: String,
) -> AppResult<Vec<TeamRelayTerminalInvitation>> {
    crate::team_relay::terminal_invitations(&state.db, &workspace_id).await
}

#[tauri::command]
pub async fn team_relay_terminal_invitation_accept(
    app: AppHandle,
    state: State<'_, AppState>,
    invitation: TeamTerminalInvitation,
) -> AppResult<TeamRelayTerminalSession> {
    let client = state
        .collaboration
        .accept_invitation(&state.db, invitation.clone())
        .await?;
    let context = match crate::team_relay::terminal_join_room(&state.db, &invitation).await {
        Ok(context) => context,
        Err(error) => {
            let _ = state.collaboration.close_client(&client.room_id);
            return Err(error);
        }
    };
    let members = match crate::team::list_members(&state.db, &client.workspace_id).await {
        Ok(members) => members,
        Err(error) => {
            let _ = crate::team_relay::terminal_leave_room(
                &state.db,
                &client.workspace_id,
                &client.room_id,
            )
            .await;
            let _ = state.collaboration.close_client(&client.room_id);
            return Err(error);
        }
    };
    let role_for = |member_id: &str| {
        members
            .iter()
            .find(|member| member.id == member_id)
            .map(|member| member.role.clone())
            .ok_or_else(|| AppError::PermissionDenied("房间成员已不在当前工作区".into()))
    };
    let host_role = match role_for(&client.host_member_id) {
        Ok(role) => role,
        Err(error) => {
            let _ = crate::team_relay::terminal_leave_room(
                &state.db,
                &client.workspace_id,
                &client.room_id,
            )
            .await;
            let _ = state.collaboration.close_client(&client.room_id);
            return Err(error);
        }
    };
    let local_role = match role_for(&client.local_member_id) {
        Ok(role) => role,
        Err(error) => {
            let _ = crate::team_relay::terminal_leave_room(
                &state.db,
                &client.workspace_id,
                &client.room_id,
            )
            .await;
            let _ = state.collaboration.close_client(&client.room_id);
            return Err(error);
        }
    };
    let joined_at = chrono::Utc::now().to_rfc3339();
    let participants = vec![
        TeamTerminalParticipant {
            member_id: client.host_member_id.clone(),
            device_id: client.host_device_id.clone(),
            role: host_role,
            joined_at: joined_at.clone(),
        },
        TeamTerminalParticipant {
            member_id: client.local_member_id.clone(),
            device_id: client.local_device_id.clone(),
            role: local_role,
            joined_at,
        },
    ];
    let connected = state.relay_terminal.connect(
        app,
        state.db.clone(),
        state.collaboration.clone(),
        state.sessions.clone(),
        crate::team_relay_terminal::ConnectRoomInput {
            room_id: client.room_id.clone(),
            workspace_id: client.workspace_id.clone(),
            mode: "participant".into(),
            terminal_session_id: None,
            local_member_id: context.member_id,
            local_device_id: context.device_id,
            after_sequence: client.next_output_sequence.saturating_sub(1),
            participants,
            control_lease: None,
        },
    );
    let connected = match connected {
        Ok(connected) => connected,
        Err(error) => {
            let _ = crate::team_relay::terminal_leave_room(
                &state.db,
                &client.workspace_id,
                &client.room_id,
            )
            .await;
            let _ = state.collaboration.close_client(&client.room_id);
            return Err(error);
        }
    };
    if let Err(error) = crate::team::record_local_audit(
        &state.db,
        &client.workspace_id,
        "relay-terminal-invitation-accepted",
        "terminalRoom",
        &client.room_id,
    )
    .await
    {
        let _ = state.relay_terminal.close(&client.room_id);
        let _ = crate::team_relay::terminal_leave_room(
            &state.db,
            &client.workspace_id,
            &client.room_id,
        )
        .await;
        let _ = state.collaboration.close_client(&client.room_id);
        return Err(error);
    }
    Ok(connected)
}

#[tauri::command]
pub async fn team_relay_terminal_output_publish(
    state: State<'_, AppState>,
    room_id: String,
    data_base64: String,
) -> AppResult<()> {
    if data_base64.len() > 128 * 1024 {
        return Err(AppError::Validation(
            "在线团队终端输出帧编码超过限制".into(),
        ));
    }
    let bytes = STANDARD
        .decode(data_base64)
        .map_err(|_| AppError::Validation("在线团队终端输出 Base64 无效".into()))?;
    state
        .relay_terminal
        .encrypt_and_enqueue_output(&state.db, &state.collaboration, &room_id, &bytes)
        .await
}

#[tauri::command]
pub async fn team_relay_terminal_input_send(
    state: State<'_, AppState>,
    room_id: String,
    lease_id: String,
    lease_generation: u64,
    data_base64: String,
) -> AppResult<()> {
    if data_base64.len() > 128 * 1024 {
        return Err(AppError::Validation(
            "在线团队终端输入帧编码超过限制".into(),
        ));
    }
    let session = state.relay_terminal.status(&room_id)?;
    let lease = session
        .control_lease
        .as_ref()
        .ok_or_else(|| AppError::PermissionDenied("当前没有在线终端控制权".into()))?;
    if session.mode != "participant"
        || lease.id != lease_id
        || lease.generation != lease_generation
        || lease.device_id != session.local_device_id
        || chrono::DateTime::parse_from_rfc3339(&lease.expires_at)
            .map(|expires| expires.with_timezone(&chrono::Utc) <= chrono::Utc::now())
            .unwrap_or(true)
    {
        return Err(AppError::PermissionDenied(
            "在线终端控制租约无效、已过期或不属于本机".into(),
        ));
    }
    let bytes = STANDARD
        .decode(data_base64)
        .map_err(|_| AppError::Validation("在线团队终端输入 Base64 无效".into()))?;
    state
        .relay_terminal
        .encrypt_and_enqueue_input(
            &state.db,
            &state.collaboration,
            &room_id,
            &lease_id,
            lease_generation,
            &bytes,
        )
        .await
}

#[tauri::command]
pub async fn team_relay_terminal_control_grant(
    app: AppHandle,
    state: State<'_, AppState>,
    room_id: String,
    device_id: String,
    duration_seconds: u64,
) -> AppResult<TeamRelayTerminalSession> {
    let session = state.relay_terminal.status(&room_id)?;
    if session.mode != "host" {
        return Err(AppError::PermissionDenied(
            "只有在线房间主持端可以授予控制权".into(),
        ));
    }
    let lease = crate::team_relay::terminal_grant_control(
        &state.db,
        &session.workspace_id,
        &room_id,
        &device_id,
        duration_seconds,
    )
    .await?;
    let room = match state
        .collaboration
        .apply_control_lease(&state.db, &room_id, lease)
        .await
    {
        Ok(room) => room,
        Err(error) => {
            let _ = crate::team_relay::terminal_revoke_control(
                &state.db,
                &session.workspace_id,
                &room_id,
            )
            .await;
            return Err(error);
        }
    };
    state.relay_terminal.update_host_control(&app, &room)
}

#[tauri::command]
pub async fn team_relay_terminal_control_revoke(
    app: AppHandle,
    state: State<'_, AppState>,
    room_id: String,
) -> AppResult<TeamRelayTerminalSession> {
    let session = state.relay_terminal.status(&room_id)?;
    if session.mode != "host" {
        return Err(AppError::PermissionDenied(
            "只有在线房间主持端可以撤销控制权".into(),
        ));
    }
    crate::team_relay::terminal_revoke_control(&state.db, &session.workspace_id, &room_id).await?;
    let room = state
        .collaboration
        .revoke_control(&state.db, &room_id)
        .await?;
    state.relay_terminal.update_host_control(&app, &room)
}

#[tauri::command]
pub async fn team_relay_terminal_room_close(
    state: State<'_, AppState>,
    room_id: String,
) -> AppResult<TeamRelayTerminalSession> {
    let session = state.relay_terminal.status(&room_id)?;
    if session.mode == "host" {
        crate::team_relay::terminal_close_room(&state.db, &session.workspace_id, &room_id).await?;
        state.collaboration.close(&state.db, &room_id).await?;
    } else {
        let _ = crate::team_relay::terminal_leave_room(&state.db, &session.workspace_id, &room_id)
            .await;
        state.collaboration.close_client(&room_id)?;
    }
    let closed = state.relay_terminal.close(&room_id)?;
    crate::team::record_local_audit(
        &state.db,
        &session.workspace_id,
        "relay-terminal-room-closed",
        "terminalRoom",
        &room_id,
    )
    .await?;
    Ok(closed)
}

#[tauri::command]
pub async fn team_terminal_room_start(
    state: State<'_, AppState>,
    workspace_id: String,
    session_id: String,
) -> AppResult<TeamTerminalRoom> {
    state.sessions.get(&session_id)?;
    let room = state
        .collaboration
        .start(&state.db, &workspace_id, &session_id)
        .await?;
    if let Err(error) = crate::team::record_local_audit(
        &state.db,
        &workspace_id,
        "terminal-room-started",
        "terminalRoom",
        &room.id,
    )
    .await
    {
        let _ = state.collaboration.close(&state.db, &room.id).await;
        return Err(error);
    }
    Ok(room)
}

#[tauri::command]
pub async fn team_terminal_room_join(
    state: State<'_, AppState>,
    room_id: String,
    device_id: String,
) -> AppResult<TeamTerminalRoom> {
    let room = state
        .collaboration
        .join(&state.db, &room_id, &device_id)
        .await?;
    if let Err(error) = crate::team::record_local_audit(
        &state.db,
        &room.workspace_id,
        "terminal-participant-joined",
        "device",
        &device_id,
    )
    .await
    {
        let _ = state
            .collaboration
            .remove_participant(&state.db, &room.id, &device_id)
            .await;
        return Err(error);
    }
    Ok(room)
}

#[tauri::command]
pub async fn team_terminal_invitation_create(
    state: State<'_, AppState>,
    room_id: String,
    recipient_device_id: String,
) -> AppResult<TeamTerminalInvitation> {
    let invitation = state
        .collaboration
        .create_invitation(&state.db, &room_id, &recipient_device_id)
        .await?;
    crate::team::record_local_audit(
        &state.db,
        &invitation.workspace_id,
        "terminal-invitation-created",
        "device",
        &recipient_device_id,
    )
    .await?;
    Ok(invitation)
}

#[tauri::command]
pub async fn team_terminal_invitation_accept(
    state: State<'_, AppState>,
    invitation: TeamTerminalInvitation,
) -> AppResult<TeamTerminalClientRoom> {
    let room = state
        .collaboration
        .accept_invitation(&state.db, invitation)
        .await?;
    if let Err(error) = crate::team::record_local_audit(
        &state.db,
        &room.workspace_id,
        "terminal-invitation-accepted",
        "terminalRoom",
        &room.room_id,
    )
    .await
    {
        let _ = state.collaboration.close_client(&room.room_id);
        return Err(error);
    }
    Ok(room)
}

#[tauri::command]
pub async fn team_terminal_output_publish(
    state: State<'_, AppState>,
    room_id: String,
    data_base64: String,
) -> AppResult<TeamTerminalFrame> {
    if data_base64.len() > 128 * 1024 {
        return Err(AppError::Validation("团队终端输出帧编码超过限制".into()));
    }
    let bytes = STANDARD
        .decode(data_base64)
        .map_err(|_| AppError::Validation("团队终端输出帧 Base64 无效".into()))?;
    state
        .collaboration
        .publish_output(&state.db, &room_id, &bytes)
        .await
}

#[tauri::command]
pub async fn team_terminal_output_encrypt(
    state: State<'_, AppState>,
    room_id: String,
    data_base64: String,
) -> AppResult<TeamTerminalEncryptedFrame> {
    if data_base64.len() > 128 * 1024 {
        return Err(AppError::Validation("团队终端输出帧编码超过限制".into()));
    }
    let bytes = STANDARD
        .decode(data_base64)
        .map_err(|_| AppError::Validation("团队终端输出帧 Base64 无效".into()))?;
    state
        .collaboration
        .publish_encrypted_output(&state.db, &room_id, &bytes)
        .await
}

#[tauri::command]
pub async fn team_terminal_output_replay(
    state: State<'_, AppState>,
    room_id: String,
    recipient_device_id: String,
    after_sequence: u64,
) -> AppResult<Vec<TeamTerminalEncryptedFrame>> {
    state
        .collaboration
        .replay_output(&state.db, &room_id, &recipient_device_id, after_sequence)
        .await
}

#[tauri::command]
pub async fn team_terminal_output_decrypt(
    state: State<'_, AppState>,
    frame: TeamTerminalEncryptedFrame,
) -> AppResult<TeamTerminalFrame> {
    state.collaboration.decrypt_output(&state.db, frame).await
}

#[tauri::command]
pub async fn team_terminal_control_grant(
    state: State<'_, AppState>,
    room_id: String,
    device_id: String,
    duration_seconds: u64,
) -> AppResult<TeamTerminalRoom> {
    let room = state
        .collaboration
        .grant_control(&state.db, &room_id, &device_id, duration_seconds)
        .await?;
    if let Err(error) = crate::team::record_local_audit(
        &state.db,
        &room.workspace_id,
        "terminal-control-granted",
        "device",
        &device_id,
    )
    .await
    {
        let _ = state
            .collaboration
            .revoke_control(&state.db, &room.id)
            .await;
        return Err(error);
    }
    Ok(room)
}

#[tauri::command]
pub async fn team_terminal_control_input(
    state: State<'_, AppState>,
    room_id: String,
    device_id: String,
    lease_id: String,
    sequence: u64,
    data_base64: String,
) -> AppResult<()> {
    let (session_id, data) = state
        .collaboration
        .receive_input(
            &state.db,
            &room_id,
            &device_id,
            &lease_id,
            sequence,
            &data_base64,
        )
        .await?;
    crate::ssh::terminal_input(state.sessions.clone(), session_id, data).await
}

#[tauri::command]
pub async fn team_terminal_control_input_encrypt(
    state: State<'_, AppState>,
    room_id: String,
    lease_id: String,
    lease_generation: u64,
    data_base64: String,
) -> AppResult<TeamTerminalEncryptedFrame> {
    if data_base64.len() > 128 * 1024 {
        return Err(AppError::Validation("团队终端输入帧编码超过限制".into()));
    }
    let bytes = STANDARD
        .decode(data_base64)
        .map_err(|_| AppError::Validation("团队终端输入帧 Base64 无效".into()))?;
    state
        .collaboration
        .encrypt_input(&state.db, &room_id, &lease_id, lease_generation, &bytes)
        .await
}

#[tauri::command]
pub async fn team_terminal_control_input_receive(
    state: State<'_, AppState>,
    frame: TeamTerminalEncryptedFrame,
) -> AppResult<()> {
    let (session_id, data) = state
        .collaboration
        .receive_encrypted_input(&state.db, frame)
        .await?;
    crate::ssh::terminal_input(state.sessions.clone(), session_id, data).await
}

#[tauri::command]
pub async fn team_terminal_control_revoke(
    state: State<'_, AppState>,
    room_id: String,
) -> AppResult<TeamTerminalRoom> {
    let room = state
        .collaboration
        .revoke_control(&state.db, &room_id)
        .await?;
    crate::team::record_local_audit(
        &state.db,
        &room.workspace_id,
        "terminal-control-revoked",
        "terminalRoom",
        &room.id,
    )
    .await?;
    Ok(room)
}

#[tauri::command]
pub fn team_terminal_room_status(
    state: State<'_, AppState>,
    room_id: String,
) -> AppResult<TeamTerminalRoom> {
    state.collaboration.status(&room_id)
}

#[tauri::command]
pub fn team_terminal_client_status(
    state: State<'_, AppState>,
    room_id: String,
) -> AppResult<TeamTerminalClientRoom> {
    state.collaboration.client_status(&room_id)
}

#[tauri::command]
pub fn team_terminal_client_close(
    state: State<'_, AppState>,
    room_id: String,
) -> AppResult<TeamTerminalClientRoom> {
    state.collaboration.close_client(&room_id)
}

#[tauri::command]
pub async fn team_terminal_room_close(
    state: State<'_, AppState>,
    room_id: String,
) -> AppResult<TeamTerminalRoom> {
    let room = state.collaboration.close(&state.db, &room_id).await?;
    crate::team::record_local_audit(
        &state.db,
        &room.workspace_id,
        "terminal-room-closed",
        "terminalRoom",
        &room.id,
    )
    .await?;
    Ok(room)
}

#[tauri::command]
pub async fn touch_id_sync_status(folder: String) -> AppResult<TouchIdSyncStatus> {
    tokio::task::spawn_blocking(move || crate::touch_id::status(&folder))
        .await
        .map_err(|error| {
            AppError::Internal(format!(
                "{}状态任务失败：{error}",
                crate::platform::biometric_name()
            ))
        })?
}

#[tauri::command]
pub async fn touch_id_sync_save(
    folder: String,
    passphrase: String,
) -> AppResult<TouchIdSyncStatus> {
    tokio::task::spawn_blocking(move || {
        let passphrase = zeroize::Zeroizing::new(passphrase);
        crate::touch_id::save(&folder, passphrase.as_str())
    })
    .await
    .map_err(|error| {
        AppError::Internal(format!(
            "{}保存任务失败：{error}",
            crate::platform::biometric_name()
        ))
    })?
}

#[tauri::command]
pub async fn touch_id_sync_delete(folder: String) -> AppResult<()> {
    tokio::task::spawn_blocking(move || crate::touch_id::delete(&folder))
        .await
        .map_err(|error| {
            AppError::Internal(format!(
                "{}删除任务失败：{error}",
                crate::platform::biometric_name()
            ))
        })?
}

#[tauri::command]
pub async fn sync_write_touch_id(
    state: State<'_, AppState>,
    folder: String,
    options: SyncOptions,
) -> AppResult<SyncResult> {
    let key_folder = folder.clone();
    let passphrase = tokio::task::spawn_blocking(move || crate::touch_id::load(&key_folder))
        .await
        .map_err(|error| {
            AppError::Internal(format!(
                "{}解锁任务失败：{error}",
                crate::platform::biometric_name()
            ))
        })??;
    crate::backup::sync_write(&state.db, &folder, passphrase.as_str(), &options).await
}

#[tauri::command]
pub async fn sync_read_touch_id(
    state: State<'_, AppState>,
    folder: String,
) -> AppResult<SyncResult> {
    let key_folder = folder.clone();
    let passphrase = tokio::task::spawn_blocking(move || crate::touch_id::load(&key_folder))
        .await
        .map_err(|error| {
            AppError::Internal(format!(
                "{}解锁任务失败：{error}",
                crate::platform::biometric_name()
            ))
        })??;
    crate::backup::sync_read(&state.db, &folder, passphrase.as_str()).await
}

#[tauri::command]
pub async fn terminal_open(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    cols: u32,
    rows: u32,
) -> AppResult<TerminalSession> {
    let profile = state.db.get_connection(&connection_id).await?;
    if profile.protocol == "local" {
        let session = state
            .local_shell
            .open(app, profile, state.logs.clone(), cols, rows)?;
        let _ = state.db.mark_connected(&connection_id).await;
        return Ok(session);
    }
    if profile.protocol == "telnet" {
        let session = state
            .telnet
            .open(app, profile, state.logs.clone(), cols, rows)?;
        let _ = state.db.mark_connected(&connection_id).await;
        return Ok(session);
    }
    if profile.protocol == "serial" {
        let options = serial_options_for_profile(&state.db, &profile).await?;
        let session = state
            .serial
            .open(app, profile, options, state.logs.clone())?;
        let _ = state.db.mark_connected(&connection_id).await;
        return Ok(session);
    }
    if profile.protocol != "ssh" {
        return Err(AppError::Validation("RDP 连接请使用远程桌面入口".into()));
    }
    let options = state
        .db
        .load_named_state::<ConnectionProtocolOptions>(&format!("cnshell.protocol.{connection_id}"))
        .await?
        .unwrap_or(ConnectionProtocolOptions {
            connection_id: connection_id.clone(),
            agent_forwarding: false,
            x11_enabled: false,
            mosh_enabled: false,
            mosh_port_start: crate::mosh::default_ports().0,
            mosh_port_end: crate::mosh::default_ports().1,
        });
    let session = if options.mosh_enabled {
        state
            .mosh
            .open(
                app,
                state.db.clone(),
                state.sessions.clone(),
                profile,
                state.logs.clone(),
                cols,
                rows,
                options.mosh_port_start,
                options.mosh_port_end,
            )
            .await?
    } else {
        crate::ssh::open_terminal(
            app,
            state.db.clone(),
            state.sessions.clone(),
            profile,
            cols,
            rows,
            state.logs.clone(),
            options.agent_forwarding,
            options.x11_enabled,
        )
        .await?
    };
    let _ = state.db.mark_connected(&connection_id).await;
    Ok(session)
}

#[tauri::command]
pub async fn terminal_input(
    state: State<'_, AppState>,
    session_id: String,
    data: String,
) -> AppResult<()> {
    route_terminal_input(&state, session_id, data).await
}

async fn route_terminal_input(state: &AppState, session_id: String, data: String) -> AppResult<()> {
    if state.local_shell.contains(&session_id) {
        return state.local_shell.input(&session_id, &data);
    }
    if state.telnet.contains(&session_id) {
        return state.telnet.input(&session_id, &data);
    }
    if state.serial.contains(&session_id) {
        return state.serial.input(&session_id, &data);
    }
    if state.mosh.contains(&session_id) {
        return state.mosh.input(&session_id, &data);
    }
    crate::ssh::terminal_input(state.sessions.clone(), session_id, data).await
}

#[tauri::command]
pub async fn terminal_resize(
    state: State<'_, AppState>,
    session_id: String,
    cols: u32,
    rows: u32,
) -> AppResult<()> {
    if state.local_shell.contains(&session_id) {
        return state.local_shell.resize(&session_id, cols, rows);
    }
    if state.telnet.contains(&session_id) {
        return state.telnet.resize(&session_id, cols, rows);
    }
    if state.serial.contains(&session_id) {
        return state.serial.resize(&session_id, cols, rows);
    }
    if state.mosh.contains(&session_id) {
        return state.mosh.resize(&session_id, cols, rows);
    }
    crate::ssh::terminal_resize(state.sessions.clone(), session_id, cols, rows).await
}

#[tauri::command]
pub async fn terminal_close(
    state: State<'_, AppState>,
    session_id: String,
    only_reconnecting: Option<bool>,
) -> AppResult<()> {
    if only_reconnecting.unwrap_or(false) {
        crate::ssh::request_cancel_reconnect(&state.sessions, &session_id)?;
    }
    let online_rooms = state
        .relay_terminal
        .list()
        .into_iter()
        .filter(|room| {
            room.mode == "host" && room.terminal_session_id.as_deref() == Some(&session_id)
        })
        .collect::<Vec<_>>();
    for room in online_rooms {
        let _ = state.relay_terminal.close(&room.room_id);
        let db = state.db.clone();
        tauri::async_runtime::spawn(async move {
            let _ = crate::team_relay::terminal_close_room(&db, &room.workspace_id, &room.room_id)
                .await;
        });
    }
    let collaboration_rooms = state.collaboration.close_terminal(&session_id);
    let mosh_session = state.mosh.contains(&session_id);
    let result = if state.local_shell.contains(&session_id) {
        state.local_shell.close(&session_id)
    } else if state.telnet.contains(&session_id) {
        state.telnet.close(&session_id)
    } else if state.serial.contains(&session_id) {
        state.serial.close(&session_id)
    } else if mosh_session {
        state.mosh.close(&session_id)
    } else {
        crate::ssh::terminal_close(state.sessions.clone(), session_id.clone()).await
    };
    if mosh_session && result.is_ok() {
        state.sessions.remove_external(&session_id);
    }
    let _ = state.logs.stop(&session_id);
    state.logs.forget(&session_id);
    state.monitor.remove(&session_id);
    for (workspace_id, room_id) in collaboration_rooms {
        let _ = crate::team::record_local_audit(
            &state.db,
            &workspace_id,
            "terminal-room-closed",
            "terminalRoom",
            &room_id,
        )
        .await;
    }
    result
}

#[tauri::command]
pub async fn zmodem_start(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    transfer_id: String,
    paths: Vec<String>,
) -> AppResult<ZmodemEvent> {
    crate::ssh::zmodem_start(app, state.sessions.clone(), session_id, transfer_id, paths).await
}

#[tauri::command]
pub async fn zmodem_cancel(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    transfer_id: String,
) -> AppResult<ZmodemEvent> {
    crate::ssh::zmodem_cancel(app, state.sessions.clone(), session_id, transfer_id).await
}

#[tauri::command]
pub async fn terminal_log_start(
    state: State<'_, AppState>,
    session_id: String,
    format: String,
    line_timestamps: bool,
    retention_days: u64,
    max_total_bytes: u64,
) -> AppResult<SessionLogStatus> {
    let profile = state.sessions.profile(&session_id)?;
    state.logs.start(
        &session_id,
        &profile.name,
        &format,
        line_timestamps,
        retention_days,
        max_total_bytes,
    )
}

#[tauri::command]
pub async fn terminal_log_stop(
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<SessionLogStatus> {
    state.logs.stop(&session_id)
}

#[tauri::command]
pub async fn terminal_log_status(
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<SessionLogStatus> {
    Ok(state.logs.status(&session_id))
}

#[tauri::command]
pub async fn terminal_log_export(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
) -> AppResult<()> {
    state.logs.export(&session_id, std::path::Path::new(&path))
}

#[tauri::command]
pub async fn batch_start(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_ids: Vec<String>,
    command: String,
    concurrency: usize,
) -> AppResult<BatchExecution> {
    let mut unique = std::collections::HashSet::new();
    let mut profiles = Vec::new();
    for id in connection_ids {
        if unique.insert(id.clone()) {
            let profile = state.db.get_connection(&id).await?;
            if profile.protocol != "ssh" {
                return Err(AppError::Validation(format!(
                    "{} 不是 SSH 连接",
                    profile.name
                )));
            }
            profiles.push(profile);
        }
    }
    state
        .batches
        .start(app, state.db.clone(), profiles, command, concurrency)
}

#[tauri::command]
pub async fn batch_get(state: State<'_, AppState>, id: String) -> AppResult<BatchExecution> {
    state.batches.get(&id)
}

#[tauri::command]
pub async fn batch_cancel(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<BatchExecution> {
    state.batches.cancel(&app, &id)
}

#[tauri::command]
pub async fn external_edit_start(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
    application: Option<String>,
) -> AppResult<ExternalEditSession> {
    state
        .external_edits
        .start(
            state.db.clone(),
            state.sessions.clone(),
            session_id,
            path,
            application,
        )
        .await
}

#[tauri::command]
pub async fn external_edit_read(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<ExternalEditSnapshot> {
    state.external_edits.read(&id)
}

#[tauri::command]
pub async fn external_edit_discard(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.external_edits.discard(&id)
}

#[tauri::command]
pub async fn sftp_list(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
    show_hidden: bool,
) -> AppResult<Vec<RemoteFile>> {
    crate::sftp::list(
        state.db.clone(),
        state.sessions.clone(),
        session_id,
        path,
        show_hidden,
    )
    .await
}

#[tauri::command]
pub async fn sftp_home(state: State<'_, AppState>, session_id: String) -> AppResult<String> {
    crate::sftp::home(state.db.clone(), state.sessions.clone(), session_id).await
}

#[tauri::command]
pub fn sftp_join_path(parent: String, name: String) -> AppResult<String> {
    crate::sftp::join_path(&parent, &name)
}

#[tauri::command]
pub async fn sftp_mkdir(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
) -> AppResult<()> {
    crate::sftp::mkdir(state.db.clone(), state.sessions.clone(), session_id, path).await
}

#[tauri::command]
pub async fn sftp_rename(
    state: State<'_, AppState>,
    session_id: String,
    source: String,
    destination: String,
) -> AppResult<()> {
    crate::sftp::rename(
        state.db.clone(),
        state.sessions.clone(),
        session_id,
        source,
        destination,
    )
    .await
}

#[tauri::command]
pub async fn sftp_delete(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
    recursive: bool,
) -> AppResult<()> {
    crate::sftp::delete(
        state.db.clone(),
        state.sessions.clone(),
        session_id,
        path,
        recursive,
    )
    .await
}

#[tauri::command]
pub async fn sftp_chmod(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
    mode: u32,
) -> AppResult<()> {
    crate::sftp::chmod(
        state.db.clone(),
        state.sessions.clone(),
        session_id,
        path,
        mode,
    )
    .await
}

#[tauri::command]
pub async fn sftp_open_text(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
) -> AppResult<crate::sftp::TextFile> {
    crate::sftp::open_text(state.db.clone(), state.sessions.clone(), session_id, path).await
}

#[tauri::command]
pub async fn sftp_save_text(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
    content: String,
    expected_modified_at: Option<u64>,
    backup: Option<bool>,
) -> AppResult<()> {
    crate::sftp::save_text(
        state.db.clone(),
        state.sessions.clone(),
        session_id,
        path,
        content,
        expected_modified_at,
        backup.unwrap_or(false),
    )
    .await
}

#[tauri::command]
pub async fn sftp_create_text(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
) -> AppResult<()> {
    crate::sftp::create_text(state.db.clone(), state.sessions.clone(), session_id, path).await
}
#[tauri::command]
pub async fn sftp_archive_start(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    path: String,
    extract: bool,
) -> AppResult<BackgroundTask> {
    let db = state.db.clone();
    let sessions = state.sessions.clone();
    Ok(state.tasks.spawn(app, "sftpArchive", move |_| async move {
        let result = crate::sftp::archive(db, sessions, session_id, path, extract).await?;
        Ok(serde_json::Value::String(result))
    }))
}
#[tauri::command]
pub async fn sftp_open_local_start(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    path: String,
    application: Option<String>,
) -> AppResult<BackgroundTask> {
    let db = state.db.clone();
    let sessions = state.sessions.clone();
    Ok(state.tasks.spawn(app, "sftpPreview", move |_| async move {
        let result = crate::sftp::open_local(db, sessions, session_id, path, application).await?;
        Ok(serde_json::Value::String(result))
    }))
}

#[tauri::command]
pub async fn sftp_directory_transfer_start(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    direction: String,
    source: String,
    destination: String,
    conflict_policy: String,
) -> AppResult<BackgroundTask> {
    let db = state.db.clone();
    let sessions = state.sessions.clone();
    Ok(state
        .tasks
        .spawn(app, "sftpDirectoryTransfer", move |cancelled| async move {
            let result = crate::sftp::transfer_directory(
                db,
                sessions,
                session_id,
                direction,
                source,
                destination,
                conflict_policy,
                cancelled,
                None,
            )
            .await?;
            Ok(serde_json::Value::String(result))
        }))
}

#[tauri::command]
pub fn task_get(state: State<'_, AppState>, id: String) -> AppResult<BackgroundTask> {
    state.tasks.get(&id)
}

#[tauri::command]
pub fn task_cancel(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.tasks.cancel(&app, &id)
}

#[tauri::command]
pub async fn transfer_enqueue(
    app: AppHandle,
    state: State<'_, AppState>,
    input: TransferInput,
) -> AppResult<TransferTask> {
    crate::sftp::enqueue(
        app,
        state.db.clone(),
        state.sessions.clone(),
        state.transfers.clone(),
        input,
    )
    .await
}

#[tauri::command]
pub async fn transfer_list(state: State<'_, AppState>) -> AppResult<Vec<TransferTask>> {
    state.db.transfers().await
}

#[tauri::command]
pub async fn transfer_cancel(state: State<'_, AppState>, id: String) -> AppResult<()> {
    if state.transfers.cancel(&id) {
        Ok(())
    } else {
        Err(AppError::NotFound(format!("传输 {id}")))
    }
}

#[tauri::command]
pub async fn transfer_pause(state: State<'_, AppState>, id: String) -> AppResult<()> {
    if state.transfers.pause(&id) {
        Ok(())
    } else {
        Err(AppError::NotFound(format!("传输 {id}")))
    }
}

#[tauri::command]
pub async fn transfer_resume(state: State<'_, AppState>, id: String) -> AppResult<()> {
    if state.transfers.resume(&id) {
        Ok(())
    } else {
        Err(AppError::NotFound(format!("传输 {id}")))
    }
}

fn retry_session_id(
    sessions: &SessionManager,
    original: &str,
    connection_id: Option<&str>,
    replacement: Option<String>,
) -> AppResult<String> {
    let candidate = replacement.as_deref().unwrap_or(original);
    if candidate != original && connection_id.is_none() {
        return Err(AppError::Validation(
            "旧任务没有记录连接信息，请重新选择文件发起传输".into(),
        ));
    }
    let profile = sessions
        .profile(candidate)
        .map_err(|_| AppError::Unavailable("传输连接已断开，请先重新连接原服务器".into()))?;
    if connection_id.is_some_and(|id| profile.id != id) {
        return Err(AppError::Validation("重试必须使用原传输连接".into()));
    }
    Ok(candidate.to_owned())
}

#[tauri::command]
pub async fn transfer_retry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    session_id: Option<String>,
) -> AppResult<TransferTask> {
    let old = state
        .db
        .transfer_by_id(&id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("传输 {id}")))?;
    if !["failed", "cancelled"].contains(&old.status.as_str()) {
        return Err(AppError::Validation("只有失败或已取消任务可以重试".into()));
    }
    let input = TransferInput {
        session_id: retry_session_id(
            &state.sessions,
            &old.session_id,
            old.connection_id.as_deref(),
            session_id,
        )?,
        direction: old.direction,
        source: old.source,
        destination: old.destination,
        conflict_policy: old.conflict_policy,
    };
    crate::sftp::enqueue_with_id(
        app,
        state.db.clone(),
        state.sessions.clone(),
        state.transfers.clone(),
        input,
        uuid::Uuid::parse_str(&old.id).unwrap_or_else(|_| uuid::Uuid::new_v4()),
    )
    .await
}

#[tauri::command]
pub async fn proxy_list(state: State<'_, AppState>) -> AppResult<Vec<ProxyProfile>> {
    state.db.proxies().await
}
#[tauri::command]
pub async fn proxy_save(
    state: State<'_, AppState>,
    input: SaveProxyInput,
) -> AppResult<ProxyProfile> {
    crate::db::validate_proxy(&input)?;
    state.sessions.clear_transports();
    let key_id = format!("proxy:{}", input.id);
    if input.proxy_type == "sshJump" || input.username.as_deref().unwrap_or("").is_empty() {
        let previous = crate::ssh::load_credential(&key_id)?;
        crate::ssh::delete_credential(&key_id)?;
        return match state.db.save_proxy(&input, None).await {
            Ok(saved) => Ok(saved),
            Err(error) => {
                restore_credential(&key_id, previous.as_deref());
                Err(error)
            }
        };
    }
    let secret = input.credential.as_deref().filter(|v| !v.is_empty());
    let previous = if secret.is_some() {
        crate::ssh::load_credential(&key_id)?
    } else {
        None
    };
    let reference = if let Some(secret) = secret {
        Some(crate::ssh::save_credential(&key_id, secret)?)
    } else {
        None
    };
    match state.db.save_proxy(&input, reference.as_deref()).await {
        Ok(saved) => Ok(saved),
        Err(error) => {
            if secret.is_some() {
                restore_credential(&key_id, previous.as_deref());
            }
            Err(error)
        }
    }
}
#[tauri::command]
pub async fn proxy_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::backup::snapshot(&state.db, "删除代理前").await?;
    state.sessions.clear_transports();
    let key_id = format!("proxy:{id}");
    let previous = crate::ssh::load_credential(&key_id)?;
    crate::ssh::delete_credential(&key_id)?;
    match state.db.delete_proxy(&id).await {
        Ok(()) => Ok(()),
        Err(error) => {
            restore_credential(&key_id, previous.as_deref());
            Err(error)
        }
    }
}
#[tauri::command]
pub async fn tunnel_list(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<Vec<PortForward>> {
    let mut items = state.db.forwards(&connection_id).await?;
    for item in &mut items {
        let (status, error) = state.tunnels.status(&item.id);
        item.status = Some(status);
        item.error = error;
    }
    Ok(items)
}
#[tauri::command]
pub async fn tunnel_save(state: State<'_, AppState>, input: PortForward) -> AppResult<PortForward> {
    state.db.save_forward(&input).await
}
#[tauri::command]
pub async fn tunnel_start(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let forward = state.db.get_forward(&id).await?;
    crate::tunnel::start(
        state.db.clone(),
        state.sessions.clone(),
        state.tunnels.clone(),
        forward,
    )
    .await
}
#[tauri::command]
pub async fn tunnel_stop(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.tunnels.stop(&id)
}
#[tauri::command]
pub async fn tunnel_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let _ = state.tunnels.stop(&id);
    state.db.delete_forward(&id).await
}

#[tauri::command]
pub async fn snippet_list(state: State<'_, AppState>) -> AppResult<Vec<CommandSnippet>> {
    state.db.snippets().await
}
#[tauri::command]
pub async fn snippet_save(
    state: State<'_, AppState>,
    input: CommandSnippet,
) -> AppResult<CommandSnippet> {
    state.db.save_snippet(&input).await
}
#[tauri::command]
pub async fn snippet_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.db.delete_snippet(&id).await
}
#[tauri::command]
pub async fn history_add(
    state: State<'_, AppState>,
    connection_id: String,
    command: String,
) -> AppResult<()> {
    let settings = state.db.get_settings().await?;
    if settings.remember_command_history {
        state.db.add_history(&connection_id, &command).await
    } else {
        Ok(())
    }
}
#[tauri::command]
pub async fn history_list(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<Vec<String>> {
    state.db.history(&connection_id).await
}

#[tauri::command]
pub async fn history_summary(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<Vec<CommandHistorySummary>> {
    state.db.history_summary(&connection_id).await
}
#[tauri::command]
pub async fn history_clear(state: State<'_, AppState>) -> AppResult<u64> {
    state.db.clear_history().await
}
#[tauri::command]
pub async fn workspace_save(state: State<'_, AppState>, value: serde_json::Value) -> AppResult<()> {
    state.db.save_workspace(&value).await
}
#[tauri::command]
pub async fn storage_report(
    state: State<'_, AppState>,
    days: u64,
    mb: u64,
    plan: Option<String>,
) -> AppResult<serde_json::Value> {
    let (history, transfers): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM command_history),(SELECT COUNT(*) FROM transfer_tasks)",
    )
    .fetch_one(&state.db.pool)
    .await?;
    let logs = state.logs.clone();
    tokio::task::spawn_blocking(move || storage_summary(logs, days, mb, plan))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
        .map(|mut v| {
            v["history"] = history.into();
            v["transfers"] = transfers.into();
            v
        })
}

fn storage_summary(
    logs: crate::session_log::SessionLogManager,
    days: u64,
    mb: u64,
    plan: Option<String>,
) -> AppResult<serde_json::Value> {
    fn cache_bytes(dir: &std::path::Path, depth: usize) -> Option<u64> {
        let meta = match std::fs::symlink_metadata(dir) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(0),
            _ => return None,
        };
        if meta.is_file() {
            return Some(meta.len());
        }
        if !meta.is_dir() {
            return Some(0);
        }
        if depth == 0 {
            return None;
        }
        let mut size = 0u64;
        for entry in std::fs::read_dir(dir).ok()? {
            size = size.saturating_add(cache_bytes(&entry.ok()?.path(), depth - 1)?);
        }
        Some(size)
    }
    let usage = logs.storage(days, mb, plan)?;
    let temp = std::env::temp_dir();
    Ok(serde_json::json!({
      "logs": usage,
      "preview": cache_bytes(&temp.join("CNshellPreview"),6),
      "editor": cache_bytes(&temp.join("CNshellExternalEdit"),6)
    }))
}
#[tauri::command]
pub async fn workspace_library_load(
    state: State<'_, AppState>,
) -> AppResult<Option<serde_json::Value>> {
    state.db.load_named_state("cnshell.library.v1").await
}
#[tauri::command]
pub async fn workspace_library_save(
    state: State<'_, AppState>,
    value: serde_json::Value,
) -> AppResult<()> {
    if value.as_array().is_none_or(|a| a.len() > 30) {
        return Err(AppError::Validation("最多保存 30 个工作区".into()));
    }
    state
        .db
        .save_named_state("cnshell.library.v1", &value)
        .await
}
#[tauri::command]
pub async fn workspace_load(state: State<'_, AppState>) -> AppResult<Option<serde_json::Value>> {
    state.db.load_workspace().await
}
#[tauri::command]
pub async fn connection_export(
    state: State<'_, AppState>,
    path: String,
    include_secrets: bool,
    passphrase: Option<String>,
) -> AppResult<()> {
    crate::backup::export(&state.db, &path, include_secrets, passphrase.as_deref()).await
}
#[tauri::command]
pub async fn connection_export_one(
    state: State<'_, AppState>,
    id: String,
    path: String,
) -> AppResult<()> {
    crate::backup::export_one(&state.db, &id, &path).await
}
#[tauri::command]
pub async fn connection_snapshots(
    state: State<'_, AppState>,
) -> AppResult<Vec<ConnectionSnapshot>> {
    crate::backup::history(&state.db).await
}
#[tauri::command]
pub async fn connection_import_preview(
    state: State<'_, AppState>,
    path: Option<String>,
    snapshot_id: Option<String>,
    passphrase: Option<String>,
) -> AppResult<ImportPreview> {
    crate::backup::preview(
        &state.db,
        path.as_deref(),
        snapshot_id.as_deref(),
        passphrase.as_deref(),
    )
    .await
}
#[tauri::command]
pub async fn connection_import(
    state: State<'_, AppState>,
    path: Option<String>,
    snapshot_id: Option<String>,
    passphrase: Option<String>,
    revision: String,
    policy: crate::backup::Policy,
) -> AppResult<ImportSummary> {
    let summary = crate::backup::apply(
        &state.db,
        path.as_deref(),
        snapshot_id.as_deref(),
        passphrase.as_deref(),
        &revision,
        policy,
    )
    .await?;
    state.sessions.clear_transports();
    Ok(summary)
}

#[tauri::command]
pub async fn monitor_snapshot(
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<MonitorSnapshot> {
    crate::monitor::snapshot(
        state.db.clone(),
        state.sessions.clone(),
        state.monitor.clone(),
        session_id,
    )
    .await
}

#[tauri::command]
pub async fn monitor_process_list(
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<Vec<ProcessInfo>> {
    crate::monitor::process_list(&state.db, &state.sessions, &session_id).await
}

#[tauri::command]
pub async fn monitor_process_signal(
    state: State<'_, AppState>,
    session_id: String,
    pid: u32,
    started_at: String,
    expected_command: String,
    signal: String,
) -> AppResult<()> {
    crate::monitor::signal_process(
        &state.db,
        &state.sessions,
        &session_id,
        pid,
        &started_at,
        &expected_command,
        &signal,
    )
    .await
}

#[tauri::command]
pub async fn monitor_network_sockets(
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<NetworkSocketReport> {
    crate::monitor::network_sockets(&state.db, &state.sessions, &session_id).await
}

#[tauri::command]
pub async fn monitor_network_diagnostic_start(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    kind: String,
    target: String,
) -> AppResult<BackgroundTask> {
    let profile = state.sessions.profile(&session_id)?;
    let db = state.db.clone();
    Ok(state
        .tasks
        .spawn(app, "networkDiagnostic", move |cancelled| async move {
            serde_json::to_value(
                crate::monitor::network_diagnostic(profile, db, kind, target, cancelled).await?,
            )
            .map_err(|error| AppError::Internal(error.to_string()))
        }))
}

#[tauri::command]
pub async fn monitor_system_info(
    state: State<'_, AppState>,
    session_id: String,
) -> AppResult<SystemInfo> {
    crate::monitor::system_info(state.db.clone(), state.sessions.clone(), session_id).await
}
#[tauri::command]
pub fn monitor_export_system_info(info: SystemInfo, path: String) -> AppResult<()> {
    crate::monitor::export_system_info(std::path::Path::new(&path), &info)
}

#[tauri::command]
pub fn rdp_preflight() -> RdpPreflight {
    crate::rdp::preflight()
}

#[tauri::command]
pub async fn rdp_displays() -> AppResult<Vec<RdpDisplay>> {
    tokio::task::spawn_blocking(crate::rdp::displays)
        .await
        .map_err(|error| AppError::Internal(format!("RDP 显示器检测任务失败：{error}")))?
}

#[tauri::command]
pub async fn rdp_options_get(
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<RdpConnectionOptions> {
    let profile = state.db.get_connection(&connection_id).await?;
    if profile.protocol != "rdp" {
        return Err(AppError::Validation("该连接不是 RDP 类型".into()));
    }
    Ok(state
        .db
        .load_named_state::<RdpConnectionOptions>(&format!("cnshell.rdp.{connection_id}"))
        .await?
        .unwrap_or_else(|| crate::rdp::default_options(connection_id)))
}

#[tauri::command]
pub async fn rdp_options_save(
    state: State<'_, AppState>,
    options: RdpConnectionOptions,
) -> AppResult<RdpConnectionOptions> {
    crate::rdp::validate_options(&options)?;
    let profile = state.db.get_connection(&options.connection_id).await?;
    if profile.protocol != "rdp" {
        return Err(AppError::Validation("该连接不是 RDP 类型".into()));
    }
    let previous_bookmark = crate::bookmark::load_rdp_drive(&options.connection_id)?;
    let existing_options = state
        .db
        .load_named_state::<RdpConnectionOptions>(&format!("cnshell.rdp.{}", options.connection_id))
        .await?;
    let bookmark_unchanged = previous_bookmark.is_some()
        && existing_options
            .as_ref()
            .is_some_and(|existing| existing.drive_path == options.drive_path);
    let bookmark_result = if bookmark_unchanged {
        Ok(())
    } else if let Some(path) = options.drive_path.as_deref() {
        crate::bookmark::save_rdp_drive(&options.connection_id, std::path::Path::new(path))
    } else {
        crate::bookmark::delete_rdp_drive(&options.connection_id)
    };
    if let Err(error) = bookmark_result {
        crate::bookmark::restore_rdp_drive(&options.connection_id, previous_bookmark.as_deref());
        return Err(error);
    }
    if let Err(error) = state
        .db
        .save_named_state(
            &format!("cnshell.rdp.{}", options.connection_id),
            &serde_json::to_value(&options)
                .map_err(|error| AppError::Internal(error.to_string()))?,
        )
        .await
    {
        crate::bookmark::restore_rdp_drive(&options.connection_id, previous_bookmark.as_deref());
        return Err(error);
    }
    Ok(options)
}

#[tauri::command]
pub async fn rdp_open(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> AppResult<TerminalSession> {
    let profile = state.db.get_connection(&connection_id).await?;
    if profile.protocol != "rdp" {
        return Err(AppError::Validation("该连接不是 RDP 类型".into()));
    }
    let options = state
        .db
        .load_named_state::<RdpConnectionOptions>(&format!("cnshell.rdp.{connection_id}"))
        .await?
        .unwrap_or_else(|| crate::rdp::default_options(connection_id.clone()));
    let session = state.rdp.open(app, profile, options)?;
    let _ = state.db.mark_connected(&connection_id).await;
    Ok(session)
}

#[tauri::command]
pub fn rdp_close(state: State<'_, AppState>, session_id: String) -> AppResult<()> {
    state.rdp.close(&session_id)
}

#[tauri::command]
pub fn rdp_focus(state: State<'_, AppState>, session_id: String) -> AppResult<()> {
    state.rdp.focus(&session_id)
}

#[tauri::command]
pub fn rdp_hide(state: State<'_, AppState>, session_id: String) -> AppResult<()> {
    state.rdp.hide(&session_id)
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> AppResult<AppSettings> {
    state.db.get_settings().await
}

#[tauri::command]
pub async fn settings_save(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> AppResult<AppSettings> {
    crate::db::validate_settings(&settings)?;
    state.db.save_settings(&settings).await?;
    Ok(settings)
}

#[tauri::command]
pub async fn mcp_status(state: State<'_, AppState>) -> AppResult<McpStatus> {
    state.mcp.status(&state.db).await
}

#[tauri::command]
pub async fn mcp_set_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> AppResult<McpStatus> {
    state
        .mcp
        .set_enabled(app, state.db.clone(), state.sessions.clone(), enabled)
        .await
}

#[tauri::command]
pub async fn mcp_settings_save(
    state: State<'_, AppState>,
    settings: McpSettings,
) -> AppResult<McpSettings> {
    crate::mcp::McpManager::save_settings(&state.db, &settings).await?;
    Ok(settings)
}

#[tauri::command]
pub async fn mcp_client_list(state: State<'_, AppState>) -> AppResult<Vec<McpClient>> {
    crate::mcp::list_clients(&state.db).await
}

#[tauri::command]
pub async fn mcp_client_create(state: State<'_, AppState>, name: String) -> AppResult<McpClient> {
    crate::mcp::create_client(&state.db, &name).await
}

#[tauri::command]
pub async fn mcp_client_grants_save(
    state: State<'_, AppState>,
    input: McpClientGrantInput,
) -> AppResult<McpClient> {
    let client = crate::mcp::save_grants(&state.db, &input).await?;
    state
        .mcp
        .invalidate_client_authorizations(&state.sessions, &input.client_id);
    Ok(client)
}

#[tauri::command]
pub async fn mcp_client_revoke(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    crate::mcp::revoke_client(&app, &state.db, &state.mcp, &state.sessions, &id).await
}

#[tauri::command]
pub async fn mcp_client_config(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<McpClientConfig> {
    let client = crate::mcp::list_clients(&state.db)
        .await?
        .into_iter()
        .find(|client| client.id == id)
        .ok_or_else(|| AppError::NotFound(format!("MCP 客户端 {id}")))?;
    crate::mcp::client_config(&app, &state.mcp, &state.db, &client).await
}

#[tauri::command]
pub fn mcp_approval_list(state: State<'_, AppState>) -> Vec<McpApproval> {
    state.mcp.approvals()
}

#[tauri::command]
pub fn mcp_approval_approve(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.mcp.decide(&id, "once")
}

#[tauri::command]
pub fn mcp_approval_reject(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.mcp.decide(&id, "reject")
}

#[tauri::command]
pub fn mcp_approval_decide(
    state: State<'_, AppState>,
    id: String,
    decision: String,
) -> AppResult<()> {
    state.mcp.decide(&id, &decision)
}

#[tauri::command]
pub async fn mcp_approval_rule_list(
    state: State<'_, AppState>,
    client_id: String,
) -> AppResult<Vec<McpApprovalRule>> {
    crate::mcp::list_approval_rules(&state.db, &client_id).await
}

#[tauri::command]
pub async fn mcp_approval_rule_revoke(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::mcp::revoke_approval_rule(&state.db, &id).await
}

#[tauri::command]
pub async fn mcp_audit_list(state: State<'_, AppState>) -> AppResult<Vec<McpAuditEvent>> {
    crate::mcp::list_audit(&state.db).await
}

#[tauri::command]
pub async fn mcp_audit_export(state: State<'_, AppState>, path: String) -> AppResult<usize> {
    crate::mcp::export_audit(&state.db, &path).await
}

#[tauri::command]
pub async fn mcp_local_grant_list(
    state: State<'_, AppState>,
    client_id: String,
) -> AppResult<Vec<McpLocalGrant>> {
    crate::mcp::list_local_grants(&state.db, &client_id).await
}

#[tauri::command]
pub async fn mcp_local_grant_create(
    app: AppHandle,
    state: State<'_, AppState>,
    client_id: String,
    direction: String,
    selection: String,
    persistent: bool,
) -> AppResult<Option<McpLocalGrant>> {
    crate::mcp::create_local_grant(
        &app, &state.db, &client_id, &direction, &selection, persistent,
    )
    .await
}

#[tauri::command]
pub async fn mcp_local_grant_revoke(state: State<'_, AppState>, id: String) -> AppResult<()> {
    crate::mcp::revoke_local_grant(&state.db, &id).await
}

#[tauri::command]
pub async fn diagnostics_export(state: State<'_, AppState>, path: String) -> AppResult<()> {
    crate::diagnostics::export(&state.db, &path).await
}

#[tauri::command]
pub fn diagnostics_environment() -> crate::diagnostics::FeedbackEnvironment {
    crate::diagnostics::feedback_environment()
}

#[tauri::command]
pub fn diagnostics_reveal(path: String) -> AppResult<()> {
    crate::diagnostics::reveal(&path)
}

#[allow(dead_code)]
fn _assert_state_types(_: Database, _: SessionManager, _: TransferManager, _: MonitorState) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_only_rebinds_to_original_connection() {
        let manager = SessionManager::default();
        manager.insert_external("new".into(), profile());
        let mut other = profile();
        other.id = "other".into();
        manager.insert_external("wrong".into(), other);
        assert_eq!(
            retry_session_id(&manager, "old", Some("source"), Some("new".into())).unwrap(),
            "new"
        );
        assert!(retry_session_id(&manager, "old", Some("source"), Some("wrong".into())).is_err());
        assert!(retry_session_id(&manager, "old", None, Some("new".into())).is_err());
        assert!(retry_session_id(&manager, "old", Some("source"), None).is_err());
        assert_eq!(
            retry_session_id(&manager, "new", None, None).unwrap(),
            "new"
        );
    }

    fn profile() -> ConnectionProfile {
        ConnectionProfile {
            id: "source".into(),
            folder_id: Some("folder".into()),
            protocol: "ssh".into(),
            name: "Server".into(),
            host: "example.test".into(),
            port: 22,
            username: "root".into(),
            auth_type: "sshAgent".into(),
            private_key_path: None,
            certificate_path: None,
            host_key_policy: "strict".into(),
            note: "note".into(),
            tags: vec!["tag".into()],
            encoding: "UTF-8".into(),
            startup_command: None,
            proxy_id: None,
            environment: Default::default(),
            has_credential: false,
            created_at: "old".into(),
            updated_at: "old".into(),
            last_connected_at: Some("old".into()),
        }
    }
    #[test]
    fn duplicate_requires_a_distinct_id_and_resets_runtime_metadata() {
        assert!(duplicate_input(profile(), "".into(), "Server 副本".into()).is_err());
        assert!(duplicate_input(profile(), "source".into(), "Server 副本".into()).is_err());
        assert!(duplicate_input(profile(), "copy".into(), "".into()).is_err());
        let duplicate = duplicate_input(profile(), "copy".into(), "Server 副本 2".into()).unwrap();
        assert_eq!(duplicate.id, "copy");
        assert_eq!(duplicate.name, "Server 副本 2");
        assert_eq!(duplicate.folder_id.as_deref(), Some("folder"));
    }
}
