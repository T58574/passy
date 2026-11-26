use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tokio::sync::Mutex;
use vault_core::{
    breach::{self, SecurityAuditReport},
    model::{
        self, Account, MergeReport, NewAccountInput, ServiceGradient, ServiceSummary, TotpConfig,
        UpdateAccountInput, Vault,
    },
    storage,
    sync::{self, ActiveSyncServer, SyncSessionInfo},
    totp::{self, ParsedTotpEntry, TotpCode},
    transfer,
};
use zeroize::{Zeroize, Zeroizing};

struct VaultRuntime {
    vault_path: PathBuf,
    biometric_blob_path: PathBuf,
    vault: Option<Vault>,
    master_password: Option<Zeroizing<String>>,
    sync_server: Option<ActiveSyncServer>,
    clipboard_gen: u64,
}

impl VaultRuntime {
    fn new(vault_path: PathBuf) -> Self {
        let biometric_blob_path = vault_path.with_file_name("biometric.enc");
        Self {
            vault_path,
            biometric_blob_path,
            vault: None,
            master_password: None,
            sync_server: None,
            clipboard_gen: 0,
        }
    }

    fn status(&self) -> VaultStatus {
        VaultStatus {
            exists: self.vault_path.exists(),
            unlocked: self.vault.is_some(),
            account_count: self
                .vault
                .as_ref()
                .map(|v| v.active_accounts().count())
                .unwrap_or(0),
            vault_path: self.vault_path.to_string_lossy().into_owned(),
            hotkey: "Alt+Space".into(),
            biometric_enrolled: self.biometric_blob_path.exists(),
        }
    }

    fn save(&self) -> Result<(), String> {
        let vault = self.vault.as_ref().ok_or("Vault is locked")?;
        let pw = self.master_password.as_ref().ok_or("Vault is locked")?;
        storage::save_vault(&self.vault_path, vault, pw).map_err(|e| e.to_string())
    }

    fn lock(&mut self) {
        if let Some(ref mut v) = self.vault {
            v.zeroize();
        }
        self.vault = None;
        self.master_password = None;
        if let Some(srv) = self.sync_server.take() {
            srv.stop();
        }
    }
}

type SharedState = Arc<Mutex<VaultRuntime>>;

#[derive(Debug, Serialize)]
struct VaultStatus {
    exists: bool,
    unlocked: bool,
    account_count: usize,
    vault_path: String,
    hotkey: String,
    biometric_enrolled: bool,
}

#[derive(Debug, Serialize)]
struct ServiceView {
    service: String,
    gradient: ServiceGradient,
    accounts: Vec<Account>,
}

#[tauri::command]
async fn get_vault_status(state: State<'_, SharedState>) -> Result<VaultStatus, String> {
    let guard = state.lock().await;
    Ok(guard.status())
}

#[tauri::command]
async fn create_vault(
    master_password: String,
    state: State<'_, SharedState>,
) -> Result<VaultStatus, String> {
    if master_password.len() < 4 {
        return Err("Master password must be at least 4 characters".into());
    }
    let mut guard = state.lock().await;
    let vault = Vault::new();
    storage::save_vault(&guard.vault_path, &vault, &master_password).map_err(|e| e.to_string())?;
    guard.vault = Some(vault);
    guard.master_password = Some(Zeroizing::new(master_password));
    Ok(guard.status())
}

#[tauri::command]
async fn unlock_vault(
    master_password: String,
    state: State<'_, SharedState>,
) -> Result<VaultStatus, String> {
    let mut guard = state.lock().await;
    let vault =
        storage::load_vault(&guard.vault_path, &master_password).map_err(|e| e.to_string())?;
    guard.vault = Some(vault);
    guard.master_password = Some(Zeroizing::new(master_password));
    Ok(guard.status())
}

#[tauri::command]
async fn get_biometric_secret_for_enroll(state: State<'_, SharedState>) -> Result<String, String> {
    let guard = state.lock().await;
    if guard.vault.is_none() {
        return Err("Vault is locked".into());
    }
    guard
        .master_password
        .as_ref()
        .map(|pw| pw.as_str().to_owned())
        .ok_or_else(|| "Master password unavailable".into())
}

#[tauri::command]
async fn save_biometric_blob(blob: String, state: State<'_, SharedState>) -> Result<(), String> {
    let guard = state.lock().await;
    if guard.vault.is_none() {
        return Err("Vault is locked".into());
    }
    std::fs::write(&guard.biometric_blob_path, blob.trim().as_bytes())
        .map_err(|e| format!("Failed to save biometric key: {e}"))
}

#[tauri::command]
async fn get_biometric_blob(state: State<'_, SharedState>) -> Result<String, String> {
    let guard = state.lock().await;
    std::fs::read_to_string(&guard.biometric_blob_path)
        .map(|s| s.trim().to_owned())
        .map_err(|e| format!("Biometric key not found: {e}"))
}

#[tauri::command]
async fn clear_biometric_blob(state: State<'_, SharedState>) -> Result<(), String> {
    let guard = state.lock().await;
    if guard.biometric_blob_path.exists() {
        std::fs::remove_file(&guard.biometric_blob_path)
            .map_err(|e| format!("Failed to remove biometric key: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
async fn lock_vault(state: State<'_, SharedState>) -> Result<(), String> {
    let mut guard = state.lock().await;
    guard.lock();
    Ok(())
}

#[tauri::command]
async fn list_services(state: State<'_, SharedState>) -> Result<Vec<ServiceSummary>, String> {
    let guard = state.lock().await;
    let vault = guard.vault.as_ref().ok_or("Vault is locked")?;
    Ok(vault.services())
}

#[tauri::command]
async fn get_service_accounts(
    service: String,
    state: State<'_, SharedState>,
) -> Result<ServiceView, String> {
    let guard = state.lock().await;
    let vault = guard.vault.as_ref().ok_or("Vault is locked")?;
    let needle = service.trim().to_lowercase();
    let mut accounts: Vec<Account> = vault
        .active_accounts()
        .filter(|a| !a.totp_only && a.service.trim().to_lowercase() == needle)
        .cloned()
        .collect();
    accounts.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(ServiceView {
        gradient: model::gradient_for_service(&service),
        service,
        accounts,
    })
}

#[tauri::command]
async fn search_accounts(
    query: String,
    state: State<'_, SharedState>,
) -> Result<Vec<Account>, String> {
    let guard = state.lock().await;
    let vault = guard.vault.as_ref().ok_or("Vault is locked")?;
    Ok(vault.search(&query).into_iter().cloned().collect())
}

#[tauri::command]
async fn add_account(
    input: NewAccountInput,
    state: State<'_, SharedState>,
) -> Result<Account, String> {
    let mut guard = state.lock().await;
    let acc = {
        let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
        vault.add_account(input)
    };
    guard.save()?;
    Ok(acc)
}

#[tauri::command]
async fn update_account(
    input: UpdateAccountInput,
    state: State<'_, SharedState>,
) -> Result<Account, String> {
    let mut guard = state.lock().await;
    let acc = {
        let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
        vault
            .update_account(input)
            .ok_or_else(|| "Account not found".to_string())?
    };
    guard.save()?;
    Ok(acc)
}

#[tauri::command]
async fn delete_account(id: String, state: State<'_, SharedState>) -> Result<(), String> {
    let mut guard = state.lock().await;
    let removed = {
        let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
        vault.delete_account(&id)
    };
    if !removed {
        return Err("Account not found".into());
    }
    guard.save()?;
    Ok(())
}

#[tauri::command]
async fn rename_service(
    old_name: String,
    new_name: String,
    state: State<'_, SharedState>,
) -> Result<usize, String> {
    if new_name.trim().is_empty() {
        return Err("Service name cannot be empty".into());
    }
    let mut guard = state.lock().await;
    let count = {
        let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
        vault.rename_service(&old_name, &new_name)
    };
    if count == 0 {
        return Err("Service not found".into());
    }
    guard.save()?;
    Ok(count)
}

#[tauri::command]
async fn delete_service(service: String, state: State<'_, SharedState>) -> Result<usize, String> {
    let mut guard = state.lock().await;
    let count = {
        let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
        vault.delete_service(&service)
    };
    if count == 0 {
        return Err("Service not found".into());
    }
    guard.save()?;
    Ok(count)
}

#[tauri::command]
async fn reset_vault(
    delete_vault_file: Option<bool>,
    state: State<'_, SharedState>,
) -> Result<VaultStatus, String> {
    let mut guard = state.lock().await;
    if delete_vault_file.unwrap_or(false) {
        guard.lock();
        if guard.vault_path.exists() {
            let _ = std::fs::remove_file(&guard.vault_path);
        }
        if guard.biometric_blob_path.exists() {
            let _ = std::fs::remove_file(&guard.biometric_blob_path);
        }
        return Ok(guard.status());
    }

    {
        let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
        vault.clear_all();
    }
    guard.save()?;
    Ok(guard.status())
}

#[tauri::command]
fn generate_password(length: usize, include_symbols: bool) -> String {
    model::generate_password(length, include_symbols)
}

#[tauri::command]
fn get_totp_code(config: TotpConfig) -> Result<TotpCode, String> {
    totp::generate_totp_now(&config).map_err(|e| e.to_string())
}

#[tauri::command]
fn parse_totp_input(input: String) -> Result<Vec<ParsedTotpEntry>, String> {
    totp::parse_totp_input(&input).map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_totp_accounts(state: State<'_, SharedState>) -> Result<Vec<Account>, String> {
    let guard = state.lock().await;
    let vault = guard.vault.as_ref().ok_or("Vault is locked")?;
    let mut items: Vec<Account> = vault
        .active_accounts()
        .filter(|a| a.totp.is_some())
        .cloned()
        .collect();
    items.sort_by(|a, b| {
        a.service
            .to_lowercase()
            .cmp(&b.service.to_lowercase())
            .then_with(|| a.username.to_lowercase().cmp(&b.username.to_lowercase()))
    });
    Ok(items)
}

#[tauri::command]
async fn import_totp_entries(
    input: String,
    state: State<'_, SharedState>,
) -> Result<usize, String> {
    let entries = totp::parse_totp_input(&input).map_err(|e| e.to_string())?;
    let mut guard = state.lock().await;
    let count = {
        let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
        let mut added = 0;
        for entry in entries {
            // Avoid exact duplicate secret if user scans the same QR twice.
            let already_exists = vault.active_accounts().any(|a| {
                a.totp
                    .as_ref()
                    .map(|t| t.secret.eq_ignore_ascii_case(&entry.config.secret))
                    .unwrap_or(false)
            });
            if already_exists {
                continue;
            }
            let service = if entry.service.is_empty() {
                "Authenticator".to_string()
            } else {
                entry.service
            };
            vault.add_account(NewAccountInput {
                service,
                username: entry.username,
                password: String::new(),
                totp: Some(entry.config),
                notes: String::new(),
                totp_only: true,
            });
            added += 1;
        }
        added
    };
    guard.save()?;
    Ok(count)
}

/// Copies a secret to the clipboard and automatically clears it after `clear_after_secs`.
#[tauri::command]
async fn copy_secret(
    text: String,
    clear_after_secs: Option<u64>,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<(), String> {
    app.clipboard()
        .write_text(text)
        .map_err(|e| e.to_string())?;

    let delay = clear_after_secs.unwrap_or(25);
    if delay > 0 {
        let clip_gen = {
            let mut guard = state.lock().await;
            guard.clipboard_gen = guard.clipboard_gen.wrapping_add(1);
            guard.clipboard_gen
        };
        let state_clone = state.inner().clone();
        let app_clone = app.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            let guard = state_clone.lock().await;
            if guard.clipboard_gen == clip_gen {
                let _ = app_clone.clipboard().clear();
            }
        });
    }
    Ok(())
}

#[tauri::command]
async fn start_wifi_sync(
    timeout_secs: Option<u64>,
    state: State<'_, SharedState>,
) -> Result<SyncSessionInfo, String> {
    let mut guard = state.lock().await;
    if let Some(prev) = guard.sync_server.take() {
        prev.stop();
    }
    let vault = guard.vault.as_ref().ok_or("Vault is locked")?.clone();
    let server = sync::start_wifi_sync_server(&vault, timeout_secs.unwrap_or(120))
        .await
        .map_err(|e| e.to_string())?;
    let info = server.info.clone();
    guard.sync_server = Some(server);
    Ok(info)
}

#[tauri::command]
async fn stop_wifi_sync(state: State<'_, SharedState>) -> Result<(), String> {
    let mut guard = state.lock().await;
    if let Some(prev) = guard.sync_server.take() {
        prev.stop();
    }
    Ok(())
}

#[tauri::command]
async fn receive_wifi_sync(
    sync_uri: String,
    state: State<'_, SharedState>,
) -> Result<MergeReport, String> {
    let incoming = sync::pull_vault_from_sync_uri(&sync_uri)
        .await
        .map_err(|e| e.to_string())?;
    let mut guard = state.lock().await;
    let report = {
        let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
        vault.merge(incoming)
    };
    guard.save()?;
    Ok(report)
}

#[tauri::command]
async fn start_wifi_receive(
    timeout_secs: Option<u64>,
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<SyncSessionInfo, String> {
    let mut guard = state.lock().await;
    if guard.vault.is_none() {
        return Err("Vault is locked".into());
    }
    if let Some(prev) = guard.sync_server.take() {
        prev.stop();
    }
    let (server, rx) = sync::start_wifi_receive_server(timeout_secs.unwrap_or(120))
        .await
        .map_err(|e| e.to_string())?;
    let info = server.info.clone();
    guard.sync_server = Some(server);

    let state_clone = state.inner().clone();
    let app_clone = app.clone();
    tokio::spawn(async move {
        if let Ok(result) = rx.await {
            match result {
                Ok(incoming) => {
                    let mut guard = state_clone.lock().await;
                    guard.sync_server = None;
                    let merge_res = (|| -> Result<MergeReport, String> {
                        let report = {
                            let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
                            vault.merge(incoming)
                        };
                        guard.save()?;
                        Ok(report)
                    })();
                    match merge_res {
                        Ok(report) => {
                            let _ = app_clone.emit("wifi-sync-received", report);
                        }
                        Err(err) => {
                            let _ = app_clone.emit("wifi-sync-error", err);
                        }
                    }
                }
                Err(err) => {
                    let _ = app_clone.emit("wifi-sync-error", err.to_string());
                }
            }
        }
    });

    Ok(info)
}

#[tauri::command]
async fn push_wifi_sync(
    push_uri: String,
    state: State<'_, SharedState>,
) -> Result<(), String> {
    let vault = {
        let guard = state.lock().await;
        guard.vault.as_ref().ok_or("Vault is locked")?.clone()
    };
    sync::push_vault_to_sync_uri(&vault, &push_uri)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn run_local_audit(state: State<'_, SharedState>) -> Result<SecurityAuditReport, String> {
    let guard = state.lock().await;
    let vault = guard.vault.as_ref().ok_or("Vault is locked")?;
    Ok(breach::local_audit(vault))
}

#[tauri::command]
async fn check_password_breaches(
    state: State<'_, SharedState>,
) -> Result<SecurityAuditReport, String> {
    let vault = {
        let guard = state.lock().await;
        guard.vault.as_ref().ok_or("Vault is locked")?.clone()
    };
    breach::check_breaches_hibp(&vault)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_vault_encrypted(
    export_password: String,
    state: State<'_, SharedState>,
) -> Result<String, String> {
    let guard = state.lock().await;
    let vault = guard.vault.as_ref().ok_or("Vault is locked")?;
    let bytes =
        transfer::export_encrypted(vault, &export_password).map_err(|e| e.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[tauri::command]
async fn import_vault_encrypted(
    data_b64: String,
    import_password: String,
    state: State<'_, SharedState>,
) -> Result<MergeReport, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data_b64.trim().as_bytes())
        .map_err(|e| e.to_string())?;
    let mut guard = state.lock().await;
    let report = {
        let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
        transfer::import_encrypted(vault, &bytes, &import_password).map_err(|e| e.to_string())?
    };
    guard.save()?;
    Ok(report)
}

#[tauri::command]
async fn export_vault_json(state: State<'_, SharedState>) -> Result<String, String> {
    let guard = state.lock().await;
    let vault = guard.vault.as_ref().ok_or("Vault is locked")?;
    transfer::export_plain_json(vault).map_err(|e| e.to_string())
}

#[tauri::command]
async fn import_vault_json(
    json_str: String,
    state: State<'_, SharedState>,
) -> Result<MergeReport, String> {
    let mut guard = state.lock().await;
    let report = {
        let vault = guard.vault.as_mut().ok_or("Vault is locked")?;
        transfer::import_json(vault, &json_str).map_err(|e| e.to_string())?
    };
    guard.save()?;
    Ok(report)
}

#[cfg(desktop)]
fn toggle_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let visible = win.is_visible().unwrap_or(false);
        let focused = win.is_focused().unwrap_or(false);
        if visible && focused {
            let _ = win.hide();
        } else {
            let _ = win.show();
            let _ = win.unminimize();
            let _ = win.set_focus();
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init());

    #[cfg(mobile)]
    {
        builder = builder
            .plugin(tauri_plugin_barcode_scanner::init())
            .plugin(tauri_plugin_biometric::init());
    }

    #[cfg(desktop)]
    {
        use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
                toggle_main_window(app);
            }))
            .plugin(
                tauri_plugin_global_shortcut::Builder::new()
                    .with_handler(|app, _shortcut, event| {
                        if event.state() == ShortcutState::Pressed {
                            toggle_main_window(app);
                        }
                    })
                    .build(),
            );

        builder = builder.setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let vault_path = data_dir.join("vault.passy");
            app.manage(Arc::new(Mutex::new(VaultRuntime::new(vault_path))));

            let shortcut = Shortcut::new(Some(Modifiers::ALT), Code::Space);
            let _ = app.global_shortcut().register(shortcut);
            Ok(())
        });
    }

    #[cfg(mobile)]
    {
        builder = builder.setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let vault_path = data_dir.join("vault.passy");
            app.manage(Arc::new(Mutex::new(VaultRuntime::new(vault_path))));
            Ok(())
        });
    }

    builder
        .invoke_handler(tauri::generate_handler![
            get_vault_status,
            create_vault,
            unlock_vault,
            lock_vault,
            list_services,
            list_totp_accounts,
            get_service_accounts,
            search_accounts,
            add_account,
            update_account,
            delete_account,
            rename_service,
            delete_service,
            reset_vault,
            generate_password,
            get_totp_code,
            parse_totp_input,
            import_totp_entries,
            copy_secret,
            start_wifi_sync,
            stop_wifi_sync,
            receive_wifi_sync,
            start_wifi_receive,
            push_wifi_sync,
            run_local_audit,
            check_password_breaches,
            export_vault_encrypted,
            import_vault_encrypted,
            export_vault_json,
            import_vault_json,
            get_biometric_secret_for_enroll,
            save_biometric_blob,
            get_biometric_blob,
            clear_biometric_blob,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Passy");
}
