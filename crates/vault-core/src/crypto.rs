use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use rand::RngCore;
use zeroize::Zeroizing;

use crate::{model::Vault, Result, VaultError};

const MAGIC: &[u8; 4] = b"PSSY";
const FORMAT_VERSION: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
/// Header layout:
/// [0..4]   magic "PSSY"
/// [4]      format version (1)
/// [5..9]   argon2 m_cost (u32 LE, KiB)
/// [9..13]  argon2 t_cost (u32 LE)
/// [13..17] argon2 p_cost (u32 LE)
/// [17..33] salt (16 bytes)
/// [33..57] xchacha20 nonce (24 bytes)
const HEADER_LEN: usize = 4 + 1 + 4 + 4 + 4 + SALT_LEN + NONCE_LEN;

/// Balanced Argon2id defaults for desktop & mobile (~64 MiB, 3 iterations, 1 lane).
pub const DEFAULT_M_COST_KIB: u32 = 64 * 1024;
pub const DEFAULT_T_COST: u32 = 3;
pub const DEFAULT_P_COST: u32 = 1;

fn derive_key(
    password: &str,
    salt: &[u8],
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
) -> Result<Zeroizing<[u8; 32]>> {
    let params = Params::new(m_cost, t_cost, p_cost, Some(32))
        .map_err(|e| VaultError::KdfFailed(e.to_string()))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|e| VaultError::KdfFailed(e.to_string()))?;
    Ok(key)
}

pub fn encrypt_vault(vault: &Vault, master_password: &str) -> Result<Vec<u8>> {
    encrypt_vault_with_params(
        vault,
        master_password,
        DEFAULT_M_COST_KIB,
        DEFAULT_T_COST,
        DEFAULT_P_COST,
    )
}

pub fn encrypt_vault_with_params(
    vault: &Vault,
    master_password: &str,
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
) -> Result<Vec<u8>> {
    let json = Zeroizing::new(serde_json::to_vec(vault)?);
    let compressed = Zeroizing::new(
        zstd::encode_all(json.as_slice(), 3)
            .map_err(|e| VaultError::Compression(e.to_string()))?,
    );

    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::rngs::OsRng.fill_bytes(&mut salt);
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);

    let key = derive_key(master_password, &salt, m_cost, t_cost, p_cost)?;
    let cipher = XChaCha20Poly1305::new(key.as_ref().into());

    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.push(FORMAT_VERSION);
    header.extend_from_slice(&m_cost.to_le_bytes());
    header.extend_from_slice(&t_cost.to_le_bytes());
    header.extend_from_slice(&p_cost.to_le_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&nonce_bytes);

    // Bind the header as AAD so tampering with KDF params or version fails authentication.
    let payload = chacha20poly1305::aead::Payload {
        msg: compressed.as_slice(),
        aad: &header,
    };
    let ciphertext = cipher
        .encrypt(XNonce::from_slice(&nonce_bytes), payload)
        .map_err(|_| VaultError::DecryptionFailed)?;

    let mut out = header;
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn decrypt_vault(data: &[u8], master_password: &str) -> Result<Vault> {
    if data.len() <= HEADER_LEN || &data[0..4] != MAGIC {
        return Err(VaultError::InvalidFormat);
    }
    let version = data[4];
    if version != FORMAT_VERSION {
        return Err(VaultError::InvalidFormat);
    }

    let m_cost = u32::from_le_bytes(data[5..9].try_into().unwrap());
    let t_cost = u32::from_le_bytes(data[9..13].try_into().unwrap());
    let p_cost = u32::from_le_bytes(data[13..17].try_into().unwrap());
    let salt = &data[17..33];
    let nonce_bytes = &data[33..57];
    let header = &data[0..HEADER_LEN];
    let ciphertext = &data[HEADER_LEN..];

    let key = derive_key(master_password, salt, m_cost, t_cost, p_cost)?;
    let cipher = XChaCha20Poly1305::new(key.as_ref().into());
    let payload = chacha20poly1305::aead::Payload {
        msg: ciphertext,
        aad: header,
    };

    let compressed = Zeroizing::new(
        cipher
            .decrypt(XNonce::from_slice(nonce_bytes), payload)
            .map_err(|_| VaultError::DecryptionFailed)?,
    );
    let json = Zeroizing::new(
        zstd::decode_all(compressed.as_slice())
            .map_err(|e| VaultError::Compression(e.to_string()))?,
    );
    let vault: Vault = serde_json::from_slice(&json)?;
    Ok(vault)
}

/// Symmetric encryption for ephemeral session keys (used by local Wi-Fi QR sync).
pub fn encrypt_with_raw_key(plaintext: &[u8], key: &[u8; 32]) -> Result<Vec<u8>> {
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
    let cipher = XChaCha20Poly1305::new(key.into());
    let ct = cipher
        .encrypt(XNonce::from_slice(&nonce_bytes), plaintext)
        .map_err(|_| VaultError::DecryptionFailed)?;
    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(out)
}

pub fn decrypt_with_raw_key(data: &[u8], key: &[u8; 32]) -> Result<Vec<u8>> {
    if data.len() <= NONCE_LEN {
        return Err(VaultError::InvalidFormat);
    }
    let (nonce_bytes, ct) = data.split_at(NONCE_LEN);
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(XNonce::from_slice(nonce_bytes), ct)
        .map_err(|_| VaultError::DecryptionFailed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NewAccountInput;

    #[test]
    fn roundtrip_encrypt_decrypt() {
        let mut vault = Vault::new();
        vault.add_account(NewAccountInput {
            service: "Steam".into(),
            username: "player@example.com".into(),
            password: "super-secret-password".into(),
            totp: None,
            notes: "main account".into(),
            totp_only: false,
        });

        let blob = encrypt_vault_with_params(&vault, "master123", 8 * 1024, 1, 1).unwrap();
        let decoded = decrypt_vault(&blob, "master123").unwrap();
        assert_eq!(decoded.accounts.len(), 1);
        assert_eq!(decoded.accounts[0].password, "super-secret-password");

        assert!(decrypt_vault(&blob, "wrong-password").is_err());
    }
}
