use chrono::{DateTime, Utc};
use rand::Rng;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "UPPERCASE")]
pub enum TotpAlgorithm {
    #[default]
    Sha1,
    Sha256,
    Sha512,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TotpConfig {
    /// Base32-encoded secret (uppercase, no spaces).
    pub secret: String,
    #[serde(default = "default_digits")]
    pub digits: u32,
    #[serde(default = "default_period")]
    pub period: u64,
    #[serde(default)]
    pub algorithm: TotpAlgorithm,
    #[serde(default)]
    pub issuer: Option<String>,
}

impl Zeroize for TotpConfig {
    fn zeroize(&mut self) {
        self.secret.zeroize();
        if let Some(ref mut issuer) = self.issuer {
            issuer.zeroize();
        }
    }
}

fn default_digits() -> u32 {
    6
}

fn default_period() -> u64 {
    30
}

impl TotpConfig {
    pub fn new(secret: impl Into<String>) -> Self {
        let cleaned: String = secret
            .into()
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect::<String>()
            .to_uppercase();
        Self {
            secret: cleaned,
            digits: 6,
            period: 30,
            algorithm: TotpAlgorithm::Sha1,
            issuer: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub service: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub totp: Option<TotpConfig>,
    #[serde(default)]
    pub notes: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub deleted: bool,
    /// When true, this entry lives exclusively in the dedicated 2FA tab (e.g. imported from Google Auth).
    #[serde(default)]
    pub totp_only: bool,
}

impl Zeroize for Account {
    fn zeroize(&mut self) {
        self.username.zeroize();
        self.password.zeroize();
        self.notes.zeroize();
        if let Some(ref mut totp) = self.totp {
            totp.zeroize();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewAccountInput {
    pub service: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub totp: Option<TotpConfig>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub totp_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateAccountInput {
    pub id: String,
    pub service: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub totp: Option<TotpConfig>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceGradient {
    pub from: String,
    pub via: String,
    pub to: String,
    pub angle: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceSummary {
    pub name: String,
    pub count: usize,
    pub gradient: ServiceGradient,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vault {
    pub version: u32,
    pub updated_at: DateTime<Utc>,
    pub accounts: Vec<Account>,
}

impl Default for Vault {
    fn default() -> Self {
        Self::new()
    }
}

impl Zeroize for Vault {
    fn zeroize(&mut self) {
        for acc in &mut self.accounts {
            acc.zeroize();
        }
        self.accounts.clear();
    }
}

impl Vault {
    pub fn new() -> Self {
        Self {
            version: 1,
            updated_at: Utc::now(),
            accounts: Vec::new(),
        }
    }

    pub fn active_accounts(&self) -> impl Iterator<Item = &Account> {
        self.accounts.iter().filter(|a| !a.deleted)
    }

    pub fn add_account(&mut self, input: NewAccountInput) -> Account {
        let now = Utc::now();
        let account = Account {
            id: Uuid::new_v4().to_string(),
            service: input.service.trim().to_string(),
            username: input.username.trim().to_string(),
            password: input.password,
            totp: input.totp,
            notes: input.notes,
            created_at: now,
            updated_at: now,
            deleted: false,
            totp_only: input.totp_only,
        };
        self.accounts.push(account.clone());
        self.updated_at = now;
        account
    }

    pub fn update_account(&mut self, input: UpdateAccountInput) -> Option<Account> {
        let now = Utc::now();
        if let Some(acc) = self.accounts.iter_mut().find(|a| a.id == input.id && !a.deleted) {
            acc.service = input.service.trim().to_string();
            acc.username = input.username.trim().to_string();
            acc.password = input.password;
            acc.totp = input.totp;
            acc.notes = input.notes;
            acc.updated_at = now;
            self.updated_at = now;
            return Some(acc.clone());
        }
        None
    }

    pub fn delete_account(&mut self, id: &str) -> bool {
        let now = Utc::now();
        if let Some(acc) = self.accounts.iter_mut().find(|a| a.id == id && !a.deleted) {
            acc.deleted = true;
            acc.updated_at = now;
            self.updated_at = now;
            return true;
        }
        false
    }

    pub fn rename_service(&mut self, old_name: &str, new_name: &str) -> usize {
        let new_trimmed = new_name.trim();
        if new_trimmed.is_empty() {
            return 0;
        }
        let needle = old_name.trim().to_lowercase();
        let now = Utc::now();
        let mut updated = 0usize;
        for acc in self.accounts.iter_mut().filter(|a| !a.deleted) {
            let current = if acc.service.trim().is_empty() {
                "other".to_string()
            } else {
                acc.service.trim().to_lowercase()
            };
            if current == needle {
                acc.service = new_trimmed.to_string();
                acc.updated_at = now;
                updated += 1;
            }
        }
        if updated > 0 {
            self.updated_at = now;
        }
        updated
    }

    pub fn delete_service(&mut self, service_name: &str) -> usize {
        let needle = service_name.trim().to_lowercase();
        let now = Utc::now();
        let mut deleted = 0usize;
        for acc in self.accounts.iter_mut().filter(|a| !a.deleted) {
            let current = if acc.service.trim().is_empty() {
                "other".to_string()
            } else {
                acc.service.trim().to_lowercase()
            };
            if current == needle {
                acc.deleted = true;
                acc.updated_at = now;
                deleted += 1;
            }
        }
        if deleted > 0 {
            self.updated_at = now;
        }
        deleted
    }

    pub fn clear_all(&mut self) {
        for acc in &mut self.accounts {
            acc.zeroize();
        }
        self.accounts.clear();
        self.updated_at = Utc::now();
    }

    pub fn services(&self) -> Vec<ServiceSummary> {
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for acc in self.active_accounts().filter(|a| !a.totp_only) {
            let key = if acc.service.is_empty() {
                "Other".to_string()
            } else {
                acc.service.clone()
            };
            *counts.entry(key).or_insert(0) += 1;
        }
        let mut list: Vec<ServiceSummary> = counts
            .into_iter()
            .map(|(name, count)| {
                let gradient = gradient_for_service(&name);
                ServiceSummary {
                    name,
                    count,
                    gradient,
                }
            })
            .collect();
        list.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        list
    }

    /// Fuzzy-friendly search across service, username, and notes.
    pub fn search(&self, query: &str) -> Vec<&Account> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.active_accounts().collect();
        }
        let tokens: Vec<&str> = q.split_whitespace().collect();
        self.active_accounts()
            .filter(|a| {
                let hay = format!(
                    "{} {} {}",
                    a.service.to_lowercase(),
                    a.username.to_lowercase(),
                    a.notes.to_lowercase()
                );
                tokens.iter().all(|t| hay.contains(t) || is_subsequence(t, &hay))
            })
            .collect()
    }

    /// Merge another vault into this one using last-write-wins per account ID.
    pub fn merge(&mut self, other: Vault) -> MergeReport {
        let mut added = 0usize;
        let mut updated = 0usize;
        let mut skipped = 0usize;

        for incoming in other.accounts {
            if let Some(existing) = self.accounts.iter_mut().find(|a| a.id == incoming.id) {
                if incoming.updated_at > existing.updated_at {
                    *existing = incoming;
                    updated += 1;
                } else {
                    skipped += 1;
                }
            } else {
                self.accounts.push(incoming);
                added += 1;
            }
        }

        if added > 0 || updated > 0 {
            self.updated_at = Utc::now();
        }
        MergeReport {
            added,
            updated,
            skipped,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct MergeReport {
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut h_chars = haystack.chars();
    for n in needle.chars() {
        if !h_chars.any(|c| c == n) {
            return false;
        }
    }
    true
}

/// Curated deep-luminous dark-theme gradient palettes (avoiding muddy grey midtones).
/// Deterministically maps any service name to a rich, high-contrast dark mesh backdrop.
pub fn gradient_for_service(service: &str) -> ServiceGradient {
    const PALETTES: &[(&str, &str, &str)] = &[
        ("#4c57b8", "#2d2a5e", "#171824"), // Royal Indigo (Google)
        ("#2a4d6e", "#1b2840", "#11141e"), // Deep Steam Sapphire
        ("#9e3f5c", "#4d2240", "#17141f"), // Velvet Rose Noir
        ("#2c7a7b", "#1c3d4d", "#11171f"), // Deep Ocean Teal
        ("#6d44b8", "#35215c", "#151320"), // Amethyst Dusk
        ("#b05a3a", "#52282a", "#18141a"), // Smoked Terracotta
        ("#2f7a5b", "#1c3d38", "#111819"), // Forest Emerald
        ("#3d63a8", "#253057", "#131622"), // Cobalt Midnight
        ("#8a4678", "#42234a", "#17131e"), // Plum Aurora
        ("#3c788a", "#23384a", "#121720"), // Glacier Slate
        ("#94682e", "#45301f", "#171514"), // Warm Bronze Noir
        ("#536399", "#2a2f4d", "#141621"), // Nordic Periwinkle
    ];

    let normalized = service.trim().to_lowercase();
    if normalized.contains("google") || normalized.contains("gmail") {
        let (f, v, t) = PALETTES[0];
        return ServiceGradient {
            from: f.to_string(),
            via: v.to_string(),
            to: t.to_string(),
            angle: 155,
        };
    }
    if normalized.contains("steam") {
        let (f, v, t) = PALETTES[1];
        return ServiceGradient {
            from: f.to_string(),
            via: v.to_string(),
            to: t.to_string(),
            angle: 165,
        };
    }

    // FNV-1a 32-bit hash for stable deterministic selection across platforms.
    let mut hash: u32 = 2166136261;
    for b in normalized.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(16777619);
    }

    let idx = (hash as usize) % PALETTES.len();
    let angle = 140 + ((hash >> 8) % 45) as u16;
    let (f, v, t) = PALETTES[idx];
    ServiceGradient {
        from: f.to_string(),
        via: v.to_string(),
        to: t.to_string(),
        angle,
    }
}

/// Cryptographically secure password generator.
pub fn generate_password(length: usize, include_symbols: bool) -> String {
    let len = length.clamp(8, 128);
    const LOWER: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
    const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    const DIGITS: &[u8] = b"23456789";
    const SYMBOLS: &[u8] = b"!@#$%^&*-_=+?";

    let mut pool = Vec::with_capacity(LOWER.len() + UPPER.len() + DIGITS.len() + SYMBOLS.len());
    pool.extend_from_slice(LOWER);
    pool.extend_from_slice(UPPER);
    pool.extend_from_slice(DIGITS);
    if include_symbols {
        pool.extend_from_slice(SYMBOLS);
    }

    let mut rng = rand::rngs::OsRng;
    let mut chars: Vec<char> = Vec::with_capacity(len);
    chars.push(LOWER[rng.gen_range(0..LOWER.len())] as char);
    chars.push(UPPER[rng.gen_range(0..UPPER.len())] as char);
    chars.push(DIGITS[rng.gen_range(0..DIGITS.len())] as char);
    if include_symbols {
        chars.push(SYMBOLS[rng.gen_range(0..SYMBOLS.len())] as char);
    }
    while chars.len() < len {
        chars.push(pool[rng.gen_range(0..pool.len())] as char);
    }
    // Fisher-Yates shuffle
    for i in (1..chars.len()).rev() {
        let j = rng.gen_range(0..=i);
        chars.swap(i, j);
    }
    chars.into_iter().collect()
}
