//! The key that protects stored secrets, kept in the OS keychain (Credential Manager,
//! Keychain, Secret Service). Without a keychain there is no key, and secrets are not stored —
//! the same rule the Electron build applies to Linux without a keyring.

use base64::{engine::general_purpose::STANDARD, Engine};

const SERVICE: &str = "Git Baba";
const ACCOUNT: &str = "secrets-master-key";

pub fn master_key() -> Option<String> {
    let entry = keyring::Entry::new(SERVICE, ACCOUNT).ok()?;
    match entry.get_password() {
        Ok(k) if STANDARD.decode(&k).map(|b| b.len() == 32).unwrap_or(false) => Some(k),
        Ok(_) | Err(keyring::Error::NoEntry) => {
            let mut bytes = [0u8; 32];
            getrandom::getrandom(&mut bytes).ok()?;
            let k = STANDARD.encode(bytes);
            entry.set_password(&k).ok()?;
            // Read back: a keychain that silently drops writes must not look available.
            (entry.get_password().ok()? == k).then_some(k)
        }
        Err(_) => None,
    }
}

/// Reads a secret file the sidecar wrote: "GB1" | iv(12) | tag(16) | ciphertext, AES-256-GCM
/// with the master key (sidecar.ts `keyEncryptor`). None when the key or the data is wrong.
pub fn decrypt(key_b64: &str, data: &[u8]) -> Option<String> {
    use aes_gcm::aead::{Aead, KeyInit};
    let key = STANDARD.decode(key_b64).ok().filter(|k| k.len() == 32)?;
    if data.len() < 31 || &data[..3] != b"GB1" {
        return None;
    }
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(&key).ok()?;
    let nonce = aes_gcm::Nonce::from_slice(&data[3..15]);
    // aes-gcm expects the tag after the ciphertext.
    let mut sealed = data[31..].to_vec();
    sealed.extend_from_slice(&data[15..31]);
    String::from_utf8(cipher.decrypt(nonce, sealed.as_slice()).ok()?).ok()
}

/// Writes a secret in the sidecar's format (sidecar.ts `keyEncryptor.encrypt`).
pub fn encrypt(key_b64: &str, plain: &str) -> Option<Vec<u8>> {
    use aes_gcm::aead::{Aead, KeyInit};
    let key = STANDARD.decode(key_b64).ok().filter(|k| k.len() == 32)?;
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(&key).ok()?;
    let mut iv = [0u8; 12];
    getrandom::getrandom(&mut iv).ok()?;
    let sealed = cipher
        .encrypt(aes_gcm::Nonce::from_slice(&iv), plain.as_bytes())
        .ok()?;
    let (ct, tag) = sealed.split_at(sealed.len() - 16);
    Some([b"GB1".as_slice(), &iv, tag, ct].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_sidecar_format() {
        use aes_gcm::aead::{Aead, KeyInit};
        let key = [7u8; 32];
        let cipher = aes_gcm::Aes256Gcm::new_from_slice(&key).unwrap();
        let iv = [3u8; 12];
        let sealed = cipher
            .encrypt(aes_gcm::Nonce::from_slice(&iv), b"tok".as_slice())
            .unwrap();
        let (ct, tag) = sealed.split_at(sealed.len() - 16);
        let file = [b"GB1".as_slice(), &iv, tag, ct].concat();
        assert_eq!(
            decrypt(&STANDARD.encode(key), &file).as_deref(),
            Some("tok")
        );
        assert_eq!(decrypt(&STANDARD.encode([8u8; 32]), &file), None);
        assert_eq!(decrypt(&STANDARD.encode(key), b"GB2"), None);
    }
}
