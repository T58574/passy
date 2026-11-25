pub mod breach;
pub mod crypto;
pub mod model;
pub mod storage;
pub mod sync;
pub mod totp;
pub mod transfer;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("invalid vault format or corrupted header")]
    InvalidFormat,
    #[error("decryption failed (wrong password or tampered data)")]
    DecryptionFailed,
    #[error("key derivation failed: {0}")]
    KdfFailed(String),
    #[error("compression error: {0}")]
    Compression(String),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid TOTP secret or URI: {0}")]
    InvalidTotp(String),
    #[error("sync error: {0}")]
    Sync(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("account not found: {0}")]
    NotFound(String),
}

pub type Result<T> = std::result::Result<T, VaultError>;
