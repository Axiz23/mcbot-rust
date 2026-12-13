use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

/// AES-256-GCM, compatible with the Bun version: base64(iv 12 + tag 16 + ciphertext), row id as AAD.
pub struct Crypto {
    cipher: Aes256Gcm,
}

impl Crypto {
    /// Loads the key or creates it on first start. A broken key file is never overwritten.
    pub fn load(path: &str) -> Result<(Crypto, bool), String> {
        let existed = Path::new(path).exists();
        let key: Vec<u8> = if existed {
            let k = hex::decode(fs::read_to_string(path).map_err(|e| e.to_string())?.trim())
                .map_err(|_| format!("Invalid key file: {path}"))?;
            if k.len() != 32 {
                return Err(format!("Invalid key file: {path}"));
            }
            k
        } else {
            let k = rand::random::<[u8; 32]>().to_vec();
            write_private(path, &hex::encode(&k)).map_err(|e| e.to_string())?;
            crate::info!("Encryption key created: {path}");
            k
        };
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
        Ok((Crypto { cipher }, existed))
    }

    pub fn encrypt(&self, plain: &str, aad: &str) -> String {
        let iv = rand::random::<[u8; 12]>();
        let out = self
            .cipher
            .encrypt(Nonce::from_slice(&iv), Payload { msg: plain.as_bytes(), aad: aad.as_bytes() })
            .expect("encryption failed");
        let (ct, tag) = out.split_at(out.len() - 16);
        let mut buf = Vec::with_capacity(out.len() + 12);
        buf.extend_from_slice(&iv);
        buf.extend_from_slice(tag);
        buf.extend_from_slice(ct);
        B64.encode(buf)
    }

    pub fn decrypt(&self, payload: &str, aad: &str) -> Option<String> {
        let buf = B64.decode(payload).ok()?;
        if buf.len() < 28 {
            return None;
        }
        let mut ct = buf[28..].to_vec();
        ct.extend_from_slice(&buf[12..28]);
        let plain = self
            .cipher
            .decrypt(Nonce::from_slice(&buf[..12]), Payload { msg: &ct, aad: aad.as_bytes() })
            .ok()?;
        String::from_utf8(plain).ok()
    }
}

fn write_private(path: &str, text: &str) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        f.write_all(text.as_bytes())
    }
    #[cfg(not(unix))]
    fs::write(path, text)
}

pub fn sha256(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}
/// 16 random bytes as 32 hex characters.
pub fn new_token() -> String {
    hex::encode(rand::random::<[u8; 16]>())
}
pub fn is_token(v: &str) -> bool {
    v.len() == 32 && v.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn new_id() -> String {
    hex::encode(rand::random::<[u8; 8]>())
}
/// Plain text from a user: no control characters, trimmed, length limited.
pub fn clean_text(v: &str, max: usize) -> String {
    v.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(max).collect()
}
