use serde::Deserialize;

use crate::{
    crypto,
    model::{MergeReport, NewAccountInput, TotpConfig, Vault},
    totp, Result,
};

/// Export vault as an encrypted `.passy` binary blob protected by `export_password`.
pub fn export_encrypted(vault: &Vault, export_password: &str) -> Result<Vec<u8>> {
    crypto::encrypt_vault(vault, export_password)
}

/// Import from an encrypted `.passy` binary blob and merge into the target vault.
pub fn import_encrypted(
    target: &mut Vault,
    data: &[u8],
    import_password: &str,
) -> Result<MergeReport> {
    let incoming = crypto::decrypt_vault(data, import_password)?;
    Ok(target.merge(incoming))
}

/// Export vault as plain JSON (user should be warned this is unencrypted).
pub fn export_plain_json(vault: &Vault) -> Result<String> {
    Ok(serde_json::to_string_pretty(vault)?)
}

/// Import from Passy plain JSON or Bitwarden JSON export automatically.
pub fn import_json(target: &mut Vault, json_str: &str) -> Result<MergeReport> {
    if let Ok(incoming_vault) = serde_json::from_str::<Vault>(json_str) {
        return Ok(target.merge(incoming_vault));
    }

    // Fallback: Bitwarden JSON export format
    let bw: BitwardenExport = serde_json::from_str(json_str)?;
    let mut added = 0usize;
    for item in bw.items {
        let Some(login) = item.login else {
            continue;
        };
        let totp_cfg = login.totp.as_deref().and_then(parse_bitwarden_totp);
        target.add_account(NewAccountInput {
            service: item.name,
            username: login.username.unwrap_or_default(),
            password: login.password.unwrap_or_default(),
            totp: totp_cfg,
            notes: item.notes.unwrap_or_default(),
            totp_only: false,
        });
        added += 1;
    }

    Ok(MergeReport {
        added,
        updated: 0,
        skipped: 0,
    })
}

fn parse_bitwarden_totp(raw: &str) -> Option<TotpConfig> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    totp::parse_totp_input(trimmed)
        .ok()
        .and_then(|mut list| list.pop().map(|e| e.config))
}

#[derive(Debug, Deserialize)]
struct BitwardenExport {
    #[serde(default)]
    items: Vec<BitwardenItem>,
}

#[derive(Debug, Deserialize)]
struct BitwardenItem {
    name: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    login: Option<BitwardenLogin>,
}

#[derive(Debug, Deserialize)]
struct BitwardenLogin {
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    totp: Option<String>,
}
