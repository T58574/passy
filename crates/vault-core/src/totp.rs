use std::time::{SystemTime, UNIX_EPOCH};

use base32::Alphabet;
use base64::Engine;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use url::Url;

use crate::{
    model::{TotpAlgorithm, TotpConfig},
    Result, VaultError,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TotpCode {
    pub code: String,
    pub remaining_seconds: u64,
    pub period: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedTotpEntry {
    pub service: String,
    pub username: String,
    pub config: TotpConfig,
}

pub fn generate_totp_now(config: &TotpConfig) -> Result<TotpCode> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| VaultError::InvalidTotp(e.to_string()))?
        .as_secs();
    generate_totp_at(config, now)
}

pub fn generate_totp_at(config: &TotpConfig, unix_seconds: u64) -> Result<TotpCode> {
    let period = if config.period == 0 { 30 } else { config.period };
    let digits = if config.digits == 0 { 6 } else { config.digits };
    let clean_secret: String = config
        .secret
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '=')
        .collect::<String>()
        .to_uppercase();

    let key = base32::decode(Alphabet::Rfc4648 { padding: false }, &clean_secret)
        .ok_or_else(|| VaultError::InvalidTotp("invalid base32 secret".into()))?;

    let counter = unix_seconds / period;
    let counter_bytes = counter.to_be_bytes();

    let hash: Vec<u8> = match config.algorithm {
        TotpAlgorithm::Sha1 => {
            let mut mac = Hmac::<Sha1>::new_from_slice(&key)
                .map_err(|e| VaultError::InvalidTotp(e.to_string()))?;
            mac.update(&counter_bytes);
            mac.finalize().into_bytes().to_vec()
        }
        TotpAlgorithm::Sha256 => {
            let mut mac = Hmac::<Sha256>::new_from_slice(&key)
                .map_err(|e| VaultError::InvalidTotp(e.to_string()))?;
            mac.update(&counter_bytes);
            mac.finalize().into_bytes().to_vec()
        }
        TotpAlgorithm::Sha512 => {
            let mut mac = Hmac::<Sha512>::new_from_slice(&key)
                .map_err(|e| VaultError::InvalidTotp(e.to_string()))?;
            mac.update(&counter_bytes);
            mac.finalize().into_bytes().to_vec()
        }
    };

    let offset = (hash[hash.len() - 1] & 0x0f) as usize;
    let binary = ((u32::from(hash[offset]) & 0x7f) << 24)
        | (u32::from(hash[offset + 1]) << 16)
        | (u32::from(hash[offset + 2]) << 8)
        | u32::from(hash[offset + 3]);

    let modulo = 10u32.pow(digits);
    let otp = binary % modulo;
    let code = format!("{:0width$}", otp, width = digits as usize);
    let remaining_seconds = period - (unix_seconds % period);

    Ok(TotpCode {
        code,
        remaining_seconds,
        period,
    })
}

/// Parses either a standard `otpauth://totp/...` URI, a Google Authenticator
/// `otpauth-migration://offline?data=...` URI, or a raw Base32 secret.
pub fn parse_totp_input(input: &str) -> Result<Vec<ParsedTotpEntry>> {
    let trimmed = input.trim();
    if trimmed.starts_with("otpauth-migration://") {
        return parse_google_auth_migration(trimmed);
    }
    if trimmed.starts_with("otpauth://") {
        return Ok(vec![parse_otpauth_uri(trimmed)?]);
    }

    // Raw base32 secret fallback
    let config = TotpConfig::new(trimmed);
    // Validate base32
    let _ = generate_totp_at(&config, 0)?;
    Ok(vec![ParsedTotpEntry {
        service: String::new(),
        username: String::new(),
        config,
    }])
}

pub fn parse_otpauth_uri(uri: &str) -> Result<ParsedTotpEntry> {
    let parsed = Url::parse(uri).map_err(|e| VaultError::InvalidTotp(e.to_string()))?;
    if parsed.scheme() != "otpauth" {
        return Err(VaultError::InvalidTotp("expected otpauth:// scheme".into()));
    }

    let label = urlencoding_decode(parsed.path().trim_start_matches('/'));
    let (label_issuer, label_account) = match label.split_once(':') {
        Some((iss, acc)) => (iss.trim().to_string(), acc.trim().to_string()),
        None => (String::new(), label.trim().to_string()),
    };

    let mut secret = None;
    let mut issuer = if label_issuer.is_empty() {
        None
    } else {
        Some(label_issuer.clone())
    };
    let mut digits = 6u32;
    let mut period = 30u64;
    let mut algorithm = TotpAlgorithm::Sha1;

    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "secret" => secret = Some(v.to_string()),
            "issuer" if !v.is_empty() => issuer = Some(v.to_string()),
            "digits" => {
                if let Ok(d) = v.parse::<u32>() {
                    digits = d;
                }
            }
            "period" => {
                if let Ok(p) = v.parse::<u64>() {
                    period = p;
                }
            }
            "algorithm" => {
                algorithm = match v.to_uppercase().as_str() {
                    "SHA256" => TotpAlgorithm::Sha256,
                    "SHA512" => TotpAlgorithm::Sha512,
                    _ => TotpAlgorithm::Sha1,
                };
            }
            _ => {}
        }
    }

    let secret = secret.ok_or_else(|| VaultError::InvalidTotp("missing secret param".into()))?;
    let mut config = TotpConfig::new(secret);
    config.digits = digits;
    config.period = period;
    config.algorithm = algorithm;
    config.issuer = issuer.clone();

    let service = issuer.unwrap_or_else(|| label_account.clone());
    Ok(ParsedTotpEntry {
        service,
        username: label_account,
        config,
    })
}

/// Decodes Google Authenticator's `otpauth-migration://offline?data=...` Protobuf payload
/// without requiring external `protoc`.
///
/// Protobuf schema:
/// message MigrationPayload {
///   repeated OtpParameters otp_parameters = 1;
/// }
/// message OtpParameters {
///   bytes secret = 1;
///   string name = 2;
///   string issuer = 3;
///   int32 algorithm = 4; // 1=SHA1, 2=SHA256, 3=SHA512
///   int32 digits = 5;    // 1=6 digits, 2=8 digits
///   int32 type = 6;      // 1=HOTP, 2=TOTP
/// }
pub fn parse_google_auth_migration(uri: &str) -> Result<Vec<ParsedTotpEntry>> {
    let parsed = Url::parse(uri).map_err(|e| VaultError::InvalidTotp(e.to_string()))?;
    let data_b64 = parsed
        .query_pairs()
        .find(|(k, _)| k == "data")
        .map(|(_, v)| v.into_owned())
        .ok_or_else(|| VaultError::InvalidTotp("missing data parameter".into()))?;

    let normalized_b64 = data_b64.replace(' ', "+");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(normalized_b64.as_bytes())
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(normalized_b64.as_bytes()))
        .map_err(|e| VaultError::InvalidTotp(format!("invalid base64: {e}")))?;

    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let (field_num, wire_type) = read_tag(&bytes, &mut pos)?;
        match (field_num, wire_type) {
            (1, 2) => {
                let sub = read_length_delimited(&bytes, &mut pos)?;
                if let Some(entry) = decode_otp_parameters(sub)? {
                    entries.push(entry);
                }
            }
            _ => skip_field(&bytes, &mut pos, wire_type)?,
        }
    }

    if entries.is_empty() {
        return Err(VaultError::InvalidTotp(
            "no TOTP entries found in migration payload".into(),
        ));
    }
    Ok(entries)
}

fn decode_otp_parameters(buf: &[u8]) -> Result<Option<ParsedTotpEntry>> {
    let mut pos = 0usize;
    let mut secret_bytes: Vec<u8> = Vec::new();
    let mut name = String::new();
    let mut issuer = String::new();
    let mut algorithm = TotpAlgorithm::Sha1;
    let mut digits = 6u32;

    while pos < buf.len() {
        let (field_num, wire_type) = read_tag(buf, &mut pos)?;
        match (field_num, wire_type) {
            (1, 2) => secret_bytes = read_length_delimited(buf, &mut pos)?.to_vec(),
            (2, 2) => {
                name = String::from_utf8_lossy(read_length_delimited(buf, &mut pos)?).into_owned()
            }
            (3, 2) => {
                issuer =
                    String::from_utf8_lossy(read_length_delimited(buf, &mut pos)?).into_owned()
            }
            (4, 0) => {
                let v = read_varint(buf, &mut pos)?;
                algorithm = match v {
                    2 => TotpAlgorithm::Sha256,
                    3 => TotpAlgorithm::Sha512,
                    _ => TotpAlgorithm::Sha1,
                };
            }
            (5, 0) => {
                let v = read_varint(buf, &mut pos)?;
                digits = if v == 2 { 8 } else { 6 };
            }
            _ => skip_field(buf, &mut pos, wire_type)?,
        }
    }

    if secret_bytes.is_empty() {
        return Ok(None);
    }

    let secret_b32 = base32::encode(Alphabet::Rfc4648 { padding: false }, &secret_bytes);
    let (service, username) = if !issuer.is_empty() {
        let user = name
            .strip_prefix(&format!("{issuer}:"))
            .unwrap_or(&name)
            .trim()
            .to_string();
        (issuer.clone(), user)
    } else if let Some((iss, acc)) = name.split_once(':') {
        (iss.trim().to_string(), acc.trim().to_string())
    } else {
        (name.clone(), name.clone())
    };

    Ok(Some(ParsedTotpEntry {
        service: service.clone(),
        username,
        config: TotpConfig {
            secret: secret_b32,
            digits,
            period: 30,
            algorithm,
            issuer: if service.is_empty() {
                None
            } else {
                Some(service)
            },
        },
    }))
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64> {
    let mut result = 0u64;
    let mut shift = 0u32;
    loop {
        if *pos >= buf.len() || shift >= 64 {
            return Err(VaultError::InvalidTotp("truncated varint".into()));
        }
        let b = buf[*pos];
        *pos += 1;
        result |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Ok(result);
        }
        shift += 7;
    }
}

fn read_tag(buf: &[u8], pos: &mut usize) -> Result<(u64, u64)> {
    let tag = read_varint(buf, pos)?;
    Ok((tag >> 3, tag & 0x7))
}

fn read_length_delimited<'a>(buf: &'a [u8], pos: &mut usize) -> Result<&'a [u8]> {
    let len = read_varint(buf, pos)? as usize;
    if *pos + len > buf.len() {
        return Err(VaultError::InvalidTotp("truncated length-delimited field".into()));
    }
    let slice = &buf[*pos..*pos + len];
    *pos += len;
    Ok(slice)
}

fn skip_field(buf: &[u8], pos: &mut usize, wire_type: u64) -> Result<()> {
    match wire_type {
        0 => {
            let _ = read_varint(buf, pos)?;
        }
        1 => *pos = (*pos + 8).min(buf.len()),
        2 => {
            let _ = read_length_delimited(buf, pos)?;
        }
        5 => *pos = (*pos + 4).min(buf.len()),
        _ => return Err(VaultError::InvalidTotp("unsupported protobuf wire type".into())),
    }
    Ok(())
}

fn urlencoding_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6238_sha1_vector() {
        // RFC 6238 test secret: "12345678901234567890" -> Base32: GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ
        let cfg = TotpConfig {
            secret: "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".into(),
            digits: 8,
            period: 30,
            algorithm: TotpAlgorithm::Sha1,
            issuer: None,
        };
        let res = generate_totp_at(&cfg, 59).unwrap();
        assert_eq!(res.code, "94287082");
    }

    #[test]
    fn parses_otpauth_uri() {
        let uri = "otpauth://totp/Steam:player%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=Steam";
        let parsed = parse_totp_input(uri).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].service, "Steam");
        assert_eq!(parsed[0].username, "player@example.com");
        assert_eq!(parsed[0].config.secret, "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn parses_google_auth_migration() {
        // Minimal protobuf: OtpParameters { secret: "12345", name: "Google:alex@gmail.com", issuer: "Google", algorithm: 1, digits: 1, type: 2 }
        let mut otp = Vec::new();
        // field 1 (secret = b"12345")
        otp.extend_from_slice(&[0x0a, 5]);
        otp.extend_from_slice(b"12345");
        // field 2 (name = "Google:alex@gmail.com")
        let name = b"Google:alex@gmail.com";
        otp.push(0x12);
        otp.push(name.len() as u8);
        otp.extend_from_slice(name);
        // field 3 (issuer = "Google")
        otp.extend_from_slice(&[0x1a, 6]);
        otp.extend_from_slice(b"Google");

        let mut payload = Vec::new();
        payload.push(0x0a);
        payload.push(otp.len() as u8);
        payload.extend_from_slice(&otp);

        let b64 = base64::engine::general_purpose::STANDARD.encode(payload);
        let uri = format!("otpauth-migration://offline?data={b64}");
        let entries = parse_google_auth_migration(&uri).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].service, "Google");
        assert_eq!(entries[0].username, "alex@gmail.com");
        assert!(!entries[0].config.secret.is_empty());
    }
}
