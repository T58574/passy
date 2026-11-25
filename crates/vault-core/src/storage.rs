use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::{crypto, model::Vault, Result};

const MAX_BACKUPS: usize = 3;

/// Atomically save the encrypted vault with rotating `.bak.1`..`.bak.3` backups.
pub fn save_vault(path: &Path, vault: &Vault, master_password: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let encrypted = crypto::encrypt_vault(vault, master_password)?;

    // Rotate existing backups before replacing the main vault file.
    if path.exists() {
        rotate_backups(path)?;
    }

    let tmp_path = temp_path_for(path);
    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(&encrypted)?;
        file.sync_all()?;
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
}

pub fn load_vault(path: &Path, master_password: &str) -> Result<Vault> {
    let bytes = fs::read(path)?;
    crypto::decrypt_vault(&bytes, master_password)
}

fn temp_path_for(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|s| s.to_os_string())
        .unwrap_or_else(|| "vault.passy".into());
    name.push(".tmp");
    path.with_file_name(name)
}

fn backup_path(path: &Path, index: usize) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|s| s.to_os_string())
        .unwrap_or_else(|| "vault.passy".into());
    name.push(format!(".bak.{index}"));
    path.with_file_name(name)
}

fn rotate_backups(path: &Path) -> Result<()> {
    for i in (1..MAX_BACKUPS).rev() {
        let src = backup_path(path, i);
        let dst = backup_path(path, i + 1);
        if src.exists() {
            let _ = fs::rename(src, dst);
        }
    }
    let first = backup_path(path, 1);
    let _ = fs::copy(path, first);
    Ok(())
}
