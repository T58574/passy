use std::net::SocketAddr;
use std::time::Duration;

use base64::Engine;
use qrcode::{render::svg, QrCode};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use url::Url;
use zeroize::Zeroizing;

use crate::{crypto, model::Vault, Result, VaultError};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncSessionInfo {
    pub uri: String,
    pub qr_svg: String,
    pub ip: String,
    pub port: u16,
    pub expires_in_seconds: u64,
}

pub struct ActiveSyncServer {
    pub info: SyncSessionInfo,
    cancel_tx: Option<oneshot::Sender<()>>,
}

impl ActiveSyncServer {
    pub fn stop(mut self) {
        if let Some(tx) = self.cancel_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Starts a one-shot encrypted local Wi-Fi HTTP server that serves the vault once
/// (or shuts down after `timeout_secs`), returning a compact QR code (`passy-sync://v1?...`).
pub async fn start_wifi_sync_server(vault: &Vault, timeout_secs: u64) -> Result<ActiveSyncServer> {
    let json = Zeroizing::new(serde_json::to_vec(vault)?);
    let compressed = Zeroizing::new(
        zstd::encode_all(json.as_slice(), 3)
            .map_err(|e| VaultError::Compression(e.to_string()))?,
    );

    let mut session_key = Zeroizing::new([0u8; 32]);
    let mut token_bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut *session_key);
    rand::rngs::OsRng.fill_bytes(&mut token_bytes);

    let encrypted_blob = crypto::encrypt_with_raw_key(&compressed, &session_key)?;
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(token_bytes);
    let key_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&*session_key);

    let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], 0)))
        .await
        .map_err(|e| VaultError::Sync(format!("failed to bind local sync port: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| VaultError::Sync(e.to_string()))?
        .port();

    let ip = local_ip_address::local_ip()
        .map(|addr| addr.to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string());

    let uri = format!("passy-sync://v1?ip={ip}&port={port}&token={token}&key={key_b64}");
    let qr_svg = render_qr_svg(&uri)?;

    let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
    let expected_path = format!("/sync/{token}");

    tokio::spawn(async move {
        let deadline = tokio::time::sleep(Duration::from_secs(timeout_secs));
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = &mut deadline => break,
                _ = &mut cancel_rx => break,
                accept_res = listener.accept() => {
                    if let Ok((mut stream, _peer)) = accept_res {
                        let mut buf = [0u8; 2048];
                        if let Ok(n) = stream.read(&mut buf).await {
                            let req = String::from_utf8_lossy(&buf[..n]);
                            let first_line = req.lines().next().unwrap_or("");
                            let expected_line = format!("GET {expected_path} ");
                            if first_line.starts_with(&expected_line) {
                                let header = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                    encrypted_blob.len()
                                );
                                let _ = stream.write_all(header.as_bytes()).await;
                                let _ = stream.write_all(&encrypted_blob).await;
                                let _ = stream.flush().await;
                                // One-shot: shut down right after successful transfer.
                                break;
                            } else {
                                let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                                let _ = stream.write_all(resp.as_bytes()).await;
                            }
                        }
                    }
                }
            }
        }
    });

    Ok(ActiveSyncServer {
        info: SyncSessionInfo {
            uri,
            qr_svg,
            ip,
            port,
            expires_in_seconds: timeout_secs,
        },
        cancel_tx: Some(cancel_tx),
    })
}

/// Client-side receiver: parses `passy-sync://v1?...`, downloads the encrypted vault
/// over local Wi-Fi, decrypts it with the ephemeral session key, and returns the `Vault`.
pub async fn pull_vault_from_sync_uri(sync_uri: &str) -> Result<Vault> {
    let parsed = Url::parse(sync_uri.trim())
        .map_err(|e| VaultError::Sync(format!("invalid sync URI: {e}")))?;
    if parsed.scheme() != "passy-sync" {
        return Err(VaultError::Sync("expected passy-sync:// URI".into()));
    }

    let mut ip = None;
    let mut port = None;
    let mut token = None;
    let mut key_b64 = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "ip" => ip = Some(v.into_owned()),
            "port" => port = Some(v.into_owned()),
            "token" => token = Some(v.into_owned()),
            "key" => key_b64 = Some(v.into_owned()),
            _ => {}
        }
    }

    let ip = ip.ok_or_else(|| VaultError::Sync("missing ip".into()))?;
    let port = port.ok_or_else(|| VaultError::Sync("missing port".into()))?;
    let token = token.ok_or_else(|| VaultError::Sync("missing token".into()))?;
    let key_b64 = key_b64.ok_or_else(|| VaultError::Sync("missing key".into()))?;

    let key_vec = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(key_b64.as_bytes())
        .map_err(|e| VaultError::Sync(format!("invalid key encoding: {e}")))?;
    if key_vec.len() != 32 {
        return Err(VaultError::Sync("invalid session key length".into()));
    }
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&key_vec);

    let url = format!("http://{ip}:{port}/sync/{token}");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| VaultError::Network(e.to_string()))?;

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| VaultError::Network(format!("cannot reach sender on local Wi-Fi: {e}")))?;

    if !resp.status().is_success() {
        return Err(VaultError::Sync(format!(
            "sender returned HTTP {}",
            resp.status()
        )));
    }

    let encrypted = resp
        .bytes()
        .await
        .map_err(|e| VaultError::Network(e.to_string()))?;

    let compressed = Zeroizing::new(crypto::decrypt_with_raw_key(&encrypted, &key)?);
    let json = Zeroizing::new(
        zstd::decode_all(compressed.as_slice())
            .map_err(|e| VaultError::Compression(e.to_string()))?,
    );
    let vault: Vault = serde_json::from_slice(&json)?;
    Ok(vault)
}

/// Starts a one-shot encrypted local Wi-Fi HTTP server that RECEIVES a vault pushed from another device
/// (e.g. Phone scans the PC's QR code and POSTs its encrypted vault to PC).
pub async fn start_wifi_receive_server(
    timeout_secs: u64,
) -> Result<(ActiveSyncServer, oneshot::Receiver<Result<Vault>>)> {
    let mut session_key = Zeroizing::new([0u8; 32]);
    let mut token_bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut *session_key);
    rand::rngs::OsRng.fill_bytes(&mut token_bytes);

    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(token_bytes);
    let key_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&*session_key);

    let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], 0)))
        .await
        .map_err(|e| VaultError::Sync(format!("failed to bind local receive port: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| VaultError::Sync(e.to_string()))?
        .port();

    let ip = local_ip_address::local_ip()
        .map(|addr| addr.to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string());

    let uri = format!("passy-push://v1?ip={ip}&port={port}&token={token}&key={key_b64}");
    let qr_svg = render_qr_svg(&uri)?;

    let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
    let (result_tx, result_rx) = oneshot::channel::<Result<Vault>>();
    let expected_path = format!("/push/{token}");

    tokio::spawn(async move {
        let deadline = tokio::time::sleep(Duration::from_secs(timeout_secs));
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                _ = &mut deadline => break,
                _ = &mut cancel_rx => break,
                accept_res = listener.accept() => {
                    if let Ok((mut stream, _peer)) = accept_res {
                        match read_http_post_body(&mut stream, &expected_path).await {
                            Ok(Some(encrypted_body)) => {
                                let decoded = (|| -> Result<Vault> {
                                    let compressed = Zeroizing::new(crypto::decrypt_with_raw_key(&encrypted_body, &session_key)?);
                                    let json = Zeroizing::new(
                                        zstd::decode_all(compressed.as_slice())
                                            .map_err(|e| VaultError::Compression(e.to_string()))?,
                                    );
                                    Ok(serde_json::from_slice(&json)?)
                                })();
                                match decoded {
                                    Ok(vault) => {
                                        let resp = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK";
                                        let _ = stream.write_all(resp.as_bytes()).await;
                                        let _ = stream.flush().await;
                                        let _ = result_tx.send(Ok(vault));
                                        break;
                                    }
                                    Err(e) => {
                                        let resp = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                                        let _ = stream.write_all(resp.as_bytes()).await;
                                        let _ = result_tx.send(Err(e));
                                        break;
                                    }
                                }
                            }
                            Ok(None) => {
                                let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                                let _ = stream.write_all(resp.as_bytes()).await;
                            }
                            Err(_) => {
                                let resp = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                                let _ = stream.write_all(resp.as_bytes()).await;
                            }
                        }
                    }
                }
            }
        }
    });

    Ok((
        ActiveSyncServer {
            info: SyncSessionInfo {
                uri,
                qr_svg,
                ip,
                port,
                expires_in_seconds: timeout_secs,
            },
            cancel_tx: Some(cancel_tx),
        },
        result_rx,
    ))
}

async fn read_http_post_body(
    stream: &mut tokio::net::TcpStream,
    expected_path: &str,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 16 * 1024 {
            return Ok(None);
        }
    };

    let header_str = String::from_utf8_lossy(&buf[..header_end]);
    let first_line = header_str.lines().next().unwrap_or("");
    let expected_prefix = format!("POST {expected_path} ");
    if !first_line.starts_with(&expected_prefix) {
        return Ok(None);
    }

    let content_length = header_str
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.eq_ignore_ascii_case("content-length") {
                v.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);

    // Cap at 16 MiB for safety
    if content_length == 0 || content_length > 16 * 1024 * 1024 {
        return Ok(None);
    }

    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_length);
    Ok(Some(body))
}

/// Client-side sender: parses `passy-push://v1?...`, encrypts the local vault with the
/// receiver's ephemeral session key, and POSTs it directly over local Wi-Fi.
pub async fn push_vault_to_sync_uri(vault: &Vault, push_uri: &str) -> Result<()> {
    let parsed = Url::parse(push_uri.trim())
        .map_err(|e| VaultError::Sync(format!("invalid push URI: {e}")))?;
    if parsed.scheme() != "passy-push" {
        return Err(VaultError::Sync("expected passy-push:// URI".into()));
    }

    let mut ip = None;
    let mut port = None;
    let mut token = None;
    let mut key_b64 = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "ip" => ip = Some(v.into_owned()),
            "port" => port = Some(v.into_owned()),
            "token" => token = Some(v.into_owned()),
            "key" => key_b64 = Some(v.into_owned()),
            _ => {}
        }
    }

    let ip = ip.ok_or_else(|| VaultError::Sync("missing ip".into()))?;
    let port = port.ok_or_else(|| VaultError::Sync("missing port".into()))?;
    let token = token.ok_or_else(|| VaultError::Sync("missing token".into()))?;
    let key_b64 = key_b64.ok_or_else(|| VaultError::Sync("missing key".into()))?;

    let key_vec = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(key_b64.as_bytes())
        .map_err(|e| VaultError::Sync(format!("invalid key encoding: {e}")))?;
    if key_vec.len() != 32 {
        return Err(VaultError::Sync("invalid session key length".into()));
    }
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&key_vec);

    let json = Zeroizing::new(serde_json::to_vec(vault)?);
    let compressed = Zeroizing::new(
        zstd::encode_all(json.as_slice(), 3)
            .map_err(|e| VaultError::Compression(e.to_string()))?,
    );
    let encrypted = crypto::encrypt_with_raw_key(&compressed, &key)?;

    let url = format!("http://{ip}:{port}/push/{token}");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| VaultError::Network(e.to_string()))?;

    let resp = client
        .post(&url)
        .body(encrypted)
        .send()
        .await
        .map_err(|e| VaultError::Network(format!("cannot reach receiver on local Wi-Fi: {e}")))?;

    if !resp.status().is_success() {
        return Err(VaultError::Sync(format!(
            "receiver returned HTTP {}",
            resp.status()
        )));
    }
    Ok(())
}

pub fn render_qr_svg(data: &str) -> Result<String> {
    let code = QrCode::new(data.as_bytes()).map_err(|e| VaultError::Sync(e.to_string()))?;
    let svg_str = code
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        .dark_color(svg::Color("#111114"))
        .light_color(svg::Color("#ffffff"))
        .quiet_zone(true)
        .build();
    Ok(svg_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NewAccountInput;

    #[tokio::test]
    async fn wifi_sync_roundtrip_localhost() {
        let mut vault = Vault::new();
        vault.add_account(NewAccountInput {
            service: "Google".into(),
            username: "alex@gmail.com".into(),
            password: "strong-password-123!".into(),
            totp: None,
            notes: "synced".into(),
            totp_only: false,
        });

        let server = start_wifi_sync_server(&vault, 15).await.unwrap();
        // Replace detected LAN IP with 127.0.0.1 for reliable sandboxed test execution
        let local_uri = server
            .info
            .uri
            .replace(&format!("ip={}", server.info.ip), "ip=127.0.0.1");

        let received = pull_vault_from_sync_uri(&local_uri).await.unwrap();
        assert_eq!(received.accounts.len(), 1);
        assert_eq!(received.accounts[0].service, "Google");
        assert_eq!(received.accounts[0].password, "strong-password-123!");
        server.stop();
    }
}
