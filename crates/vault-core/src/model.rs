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

    pub fn services(&self) -> Vec<ServiceSummary> {
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for acc in self.active_accounts() {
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

/// Curated dark-theme-friendly pastel/moody gradient palettes inspired by the Figma mockup.
/// Deterministically maps any service name to a distinct, harmonious gradient.
pub fn gradient_for_service(service: &str) -> ServiceGradient {
    const PALETTES: &[(&str, &str, &str)] = &[
        ("#6c72b8", "#8f7db2", "#cca3cc"), // Lavender mist (Google style)
        ("#353b48", "#232733", "#15171e"), // Obsidian slate (Steam style)
        ("#b66b6b", "#778a94", "#6fa89c"), // Terracotta to seafoam (Search hub style)
        ("#5b6abf", "#6d5b97", "#a5698f"), // Indigo plum
        ("#3b7a8c", "#4b6b8a", "#786b99"), // Arctic teal to twilight
        ("#8c5e78", "#6b5d8c", "#547694"), // Dusty rose to steel blue
        ("#4c8577", "#48748a", "#5f6899"), // Sage emerald to slate
        ("#9e6b5c", "#8f6a7d", "#6d749c"), // Warm copper to periwinkle
        ("#526c8c", "#5e7d8a", "#7da398"), // Nordic blue to mint
        ("#7d629e", "#636fa4", "#5c8ca4"), // Amethyst to ocean
        ("#8c6954", "#7d5e6d", "#5e5c7a"), // Amber dusk
        ("#4a7c6b", "#5c7566", "#7a7862"), // Moss & olive mist
    ];

    let normalized = service.trim().to_lowercase();
    if normalized == "google" {
        let (f, v, t) = PALETTES[0];
        return ServiceGradient {
            from: f.to_string(),
            via: v.to_string(),
            to: t.to_string(),
            angle: 160,
        };
    }
    if normalized == "steam" {
        let (f, v, t) = PALETTES[1];
        return ServiceGradient {
            from: f.to_string(),
            via: v.to_string(),
            to: t.to_string(),
            angle: 170,
        };
    }

    // FNV-1a 32-bit hash for stable deterministic selection across platforms.
    let mut hash: u32 = 2166136261;
    for b in normalized.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(16777619);
    }

    let idx = (hash as usize) % PALETTES.len();
    let angle = 135 + ((hash >> 8) % 60) as u16;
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
