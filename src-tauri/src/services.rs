use crate::{
    AppState,
    error::{AppError, AppResult},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};
use tauri::State;

#[derive(Debug, serde::Serialize)]
pub struct Unit {
    name: String,
    active: String,
    sub: String,
    enabled: String,
    description: String,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
    Logs,
}

const LIST: &str = r#"export LC_ALL=C SYSTEMD_COLORS=0; command -v systemctl >/dev/null || { echo '需要 systemd 和 systemctl' >&2; exit 1; }; systemctl --no-pager --no-legend --plain --full list-units --all --type=service || exit 1; echo __FILES__; systemctl --no-pager --no-legend --full list-unit-files --type=service"#;

fn valid(name: &str) -> bool {
    name.len() <= 255
        && name.len() > 8
        && !name.starts_with('-')
        && name.ends_with(".service")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@_.:-".contains(&b))
}
fn parse(output: &str) -> AppResult<Vec<Unit>> {
    let mut result = BTreeMap::new();
    let mut files = false;
    for line in output.lines() {
        if line.trim() == "__FILES__" {
            files = true;
            continue;
        }
        let mut cols = line.split_whitespace();
        let Some(name) = cols.next().filter(|n| valid(n)) else {
            continue;
        };
        let entry = result.entry(name).or_insert_with(|| Unit {
            name: name.into(),
            active: "unloaded".into(),
            sub: String::new(),
            enabled: "—".into(),
            description: String::new(),
        });
        if files {
            entry.enabled = cols.next().unwrap_or("—").into();
        } else {
            cols.next();
            entry.active = cols.next().unwrap_or("unknown").into();
            entry.sub = cols.next().unwrap_or("").into();
            entry.description = cols.collect::<Vec<_>>().join(" ");
        }
    }
    if !files {
        return Err(AppError::Unavailable(
            "未收到完整的 systemd 服务列表".into(),
        ));
    }
    Ok(result.into_values().collect())
}
fn command(action: Action, unit: &str) -> AppResult<String> {
    if !valid(unit) {
        return Err(AppError::Validation("服务名称无效".into()));
    }
    let verb = match action {
        Action::Logs => return Ok(format!("journalctl --no-pager -n 100 --unit='{unit}'")),
        Action::Start => "start",
        Action::Stop => "stop",
        Action::Restart => "restart",
        Action::Enable => "enable",
        Action::Disable => "disable",
    };
    Ok(format!(
        "systemctl --no-pager --no-ask-password {verb} -- '{unit}'"
    ))
}
async fn run(state: &AppState, id: &str, cmd: &str) -> AppResult<String> {
    let profile = state.sessions.profile(id)?;
    if profile.protocol != "ssh" {
        return Err(AppError::Unavailable("需要 SSH 连接".into()));
    }
    let result = crate::ssh::execute_pooled_command(
        &state.db,
        &state.sessions,
        &profile,
        cmd,
        Arc::new(AtomicBool::new(false)),
        Duration::from_secs(30),
        2 * 1024 * 1024,
    )
    .await?;
    if result.exit_code != 0 {
        return Err(AppError::Unavailable(format!(
            "操作未成功（{}） {}",
            result.exit_code,
            result.stderr.trim().chars().take(600).collect::<String>()
        )));
    }
    if result.truncated {
        return Err(AppError::Unavailable(
            "服务输出超过 2 MiB，请在终端中查看".into(),
        ));
    }
    Ok(result.stdout)
}
#[tauri::command]
pub async fn service_list(state: State<'_, AppState>, session_id: String) -> AppResult<Vec<Unit>> {
    parse(&run(&state, &session_id, LIST).await?)
}
#[tauri::command]
pub async fn service_action(
    state: State<'_, AppState>,
    session_id: String,
    unit: String,
    action: Action,
) -> AppResult<String> {
    run(&state, &session_id, &command(action, &unit)?).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combine_loaded_and_installed() {
        let units=parse("bus.service loaded active running Bus manager\n__FILES__\nbus.service enabled enabled\nother.service disabled enabled").unwrap();
        assert_eq!(units.len(), 2);
        assert_eq!(units[0].active, "active");
        assert_eq!(units[0].enabled, "enabled");
        assert_eq!(units[1].active, "unloaded");
        assert!(parse("unavailable").is_err());
    }
    #[test]
    fn only_service_units() {
        assert!(
            command(Action::Logs, "example@42.service")
                .unwrap()
                .contains("-n 100")
        );
        assert!(command(Action::Stop, "example.timer").is_err());
        assert!(command(Action::Start, "first second.service").is_err());
    }
}
