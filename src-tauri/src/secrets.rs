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
