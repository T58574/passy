use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::{model::Vault, Result, VaultError};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountAuditItem {
    pub account_id: String,
    pub service: String,
    pub username: String,
    pub is_weak: bool,
    pub is_reused: bool,
    pub missing_2fa: bool,
    /// Number of times this password appeared in known breaches (None = not checked online yet).
    pub breach_count: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityAuditReport {
    pub total_accounts: usize,
    pub weak_count: usize,
    pub reused_count: usize,
    pub missing_2fa_count: usize,
    pub breached_count: usize,
    pub items: Vec<AccountAuditItem>,
}

/// Fast offline hygiene check (weak passwords, reused passwords, missing 2FA).
pub fn local_audit(vault: &Vault) -> SecurityAuditReport {
    let mut password_freq: HashMap<&str, usize> = HashMap::new();
    for acc in vault.active_accounts().filter(|a| !a.totp_only) {
        if !acc.password.is_empty() {
            *password_freq.entry(acc.password.as_str()).or_insert(0) += 1;
        }
    }

    let mut items = Vec::new();
    let mut weak_count = 0;
    let mut reused_count = 0;
    let mut missing_2fa_count = 0;

    for acc in vault.active_accounts().filter(|a| !a.totp_only) {
        let is_weak = is_weak_password(&acc.password);
        let is_reused = password_freq
            .get(acc.password.as_str())
            .copied()
            .unwrap_or(0)
            > 1;
        let missing_2fa = acc.totp.is_none();

        if is_weak {
            weak_count += 1;
        }
        if is_reused {
            reused_count += 1;
        }
        if missing_2fa {
            missing_2fa_count += 1;
        }

        items.push(AccountAuditItem {
            account_id: acc.id.clone(),
            service: acc.service.clone(),
            username: acc.username.clone(),
            is_weak,
            is_reused,
            missing_2fa,
            breach_count: None,
        });
    }

    SecurityAuditReport {
        total_accounts: items.len(),
        weak_count,
        reused_count,
        missing_2fa_count,
        breached_count: 0,
        items,
    }
}

/// Privacy-preserving online breach check using Have I Been Pwned k-Anonymity API.
/// Only the first 5 hex characters of each password's SHA-1 hash are sent;
/// the password itself NEVER leaves the device.
pub async fn check_breaches_hibp(vault: &Vault) -> Result<SecurityAuditReport> {
    let mut report = local_audit(vault);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("Passy-Password-Manager/0.1")
        .build()
        .map_err(|e| VaultError::Network(e.to_string()))?;

    // Deduplicate prefixes to minimize network requests.
    let mut prefix_cache: HashMap<String, HashMap<String, u64>> = HashMap::new();
    let mut breached_count = 0usize;

    for item in &mut report.items {
        let Some(acc) = vault
            .active_accounts()
            .find(|a| a.id == item.account_id)
        else {
            continue;
        };
        if acc.password.is_empty() {
            item.breach_count = Some(0);
            continue;
        }

        let (prefix, suffix) = sha1_prefix_suffix(&acc.password);
        if !prefix_cache.contains_key(&prefix) {
            let url = format!("https://api.pwnedpasswords.com/range/{prefix}");
            let resp = client
                .get(&url)
                .header("Add-Padding", "true")
                .send()
                .await
                .map_err(|e| VaultError::Network(format!("HIBP request failed: {e}")))?;

            if !resp.status().is_success() {
                return Err(VaultError::Network(format!(
                    "HIBP returned HTTP {}",
                    resp.status()
                )));
            }
            let body = resp
                .text()
                .await
                .map_err(|e| VaultError::Network(e.to_string()))?;
            prefix_cache.insert(prefix.clone(), parse_hibp_range(&body));
        }

        let count = prefix_cache
            .get(&prefix)
            .and_then(|m| m.get(&suffix))
            .copied()
            .unwrap_or(0);
        if count > 0 {
            breached_count += 1;
        }
        item.breach_count = Some(count);
    }

    report.breached_count = breached_count;
    Ok(report)
}

pub fn sha1_prefix_suffix(password: &str) -> (String, String) {
    let mut hasher = Sha1::new();
    hasher.update(password.as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02X}")).collect();
    (hex[..5].to_string(), hex[5..].to_string())
}

pub fn parse_hibp_range(body: &str) -> HashMap<String, u64> {
    let mut map = HashMap::new();
    for line in body.lines() {
        if let Some((suffix, count_str)) = line.trim().split_once(':') {
            if let Ok(count) = count_str.trim().parse::<u64>() {
                if count > 0 {
                    map.insert(suffix.trim().to_uppercase(), count);
                }
            }
        }
    }
    map
}

fn is_weak_password(pw: &str) -> bool {
    if pw.len() < 10 {
        return true;
    }
    let classes = [
        pw.chars().any(|c| c.is_ascii_lowercase()),
        pw.chars().any(|c| c.is_ascii_uppercase()),
        pw.chars().any(|c| c.is_ascii_digit()),
        pw.chars().any(|c| !c.is_alphanumeric()),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    classes < 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_prefix_matches_known_hibp_vector() {
        // SHA-1("password") = 5BAA61E4C9B93F3F0682250B6CF8331B7EE68FD8
        let (prefix, suffix) = sha1_prefix_suffix("password");
        assert_eq!(prefix, "5BAA6");
        assert_eq!(suffix, "1E4C9B93F3F0682250B6CF8331B7EE68FD8");

        let parsed = parse_hibp_range("1E4C9B93F3F0682250B6CF8331B7EE68FD8:9545824\r\n000000:0\r\n");
        assert_eq!(parsed.get(&suffix), Some(&9545824));
    }
}
