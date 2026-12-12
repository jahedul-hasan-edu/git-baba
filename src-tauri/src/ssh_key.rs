//! `inspectSshKey` (src/main/git/sshKeys.ts): whether a private key file is passphrase protected
//! and its SHA256 fingerprint (from the key itself, OpenSSH format only). Never reads beyond the
//! public part of the key.

use base64::Engine;
use sha2::{Digest, Sha256};
use std::path::Path;

const MAX_KEY_FILE: u64 = 64 * 1024;

pub struct KeyDetails {
    pub encrypted: bool,
    pub fingerprint: Option<String>,
}

/// None wherever the original throws (missing, not a key, PuTTY, damaged).
pub fn inspect(file: &Path) -> Option<KeyDetails> {
    let meta = std::fs::metadata(file).ok()?;
    if !meta.is_file() || meta.len() > MAX_KEY_FILE {
        return None;
    }
    let text = String::from_utf8_lossy(&std::fs::read(file).ok()?).into_owned();
    if text
        .split('\n')
        .any(|l| l.starts_with("PuTTY-User-Key-File"))
    {
        return None;
    }
    const BEGIN: &str = "-----BEGIN OPENSSH PRIVATE KEY-----";
    const END: &str = "-----END OPENSSH PRIVATE KEY-----";
    if let Some(b) = text.find(BEGIN) {
        if let Some(e) = text[b + BEGIN.len()..].find(END) {
            return parse_openssh(&decode_lenient(&text[b + BEGIN.len()..b + BEGIN.len() + e]));
        }
    }
    let pem = regex::Regex::new(r"-----BEGIN (RSA |EC |DSA )?PRIVATE KEY-----").unwrap();
    if pem.is_match(&text) {
        let enc = regex::Regex::new(r"Proc-Type:\s*4,ENCRYPTED").unwrap();
        return Some(KeyDetails {
            encrypted: enc.is_match(&text),
            fingerprint: None,
        });
    }
    if text.contains("-----BEGIN ENCRYPTED PRIVATE KEY-----") {
        return Some(KeyDetails {
            encrypted: true,
            fingerprint: None,
        });
    }
    None
}

/// Node's `Buffer.from(s, 'base64')`: skips characters outside the alphabet, padding optional.
fn decode_lenient(s: &str) -> Vec<u8> {
    let mut clean: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '-' | '_'))
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    if clean.len() % 4 == 1 {
        clean.pop();
    }
    base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(clean.as_bytes())
        .unwrap_or_default()
}

/// openssh-key-v1: magic, ciphername, kdfname, kdfoptions, nkeys, public key blob, …
fn parse_openssh(buf: &[u8]) -> Option<KeyDetails> {
    const MAGIC: &[u8] = b"openssh-key-v1\0";
    if buf.get(..MAGIC.len()) != Some(MAGIC) {
        return None;
    }
    let mut off = MAGIC.len();
    // Like readUInt32BE (fails past the end) and subarray (stops at the end).
    let read = |off: &mut usize| -> Option<Vec<u8>> {
        let len = u32::from_be_bytes(buf.get(*off..*off + 4)?.try_into().ok()?) as usize;
        *off += 4;
        let s = buf[(*off).min(buf.len())..off.saturating_add(len).min(buf.len())].to_vec();
        *off = off.saturating_add(len);
        Some(s)
    };
    let cipher = read(&mut off)?;
    read(&mut off)?; // kdfname
    read(&mut off)?; // kdfoptions
    off = off.saturating_add(4); // number of keys
    let public = read(&mut off)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(&public));
    Some(KeyDetails {
        encrypted: cipher != b"none",
        fingerprint: Some(format!("SHA256:{}", b64.trim_end_matches('='))),
    })
}

#[cfg(test)]
mod tests {
    use super::parse_openssh;

    #[test]
    fn reads_cipher_and_fingerprint() {
        let s = |b: &[u8]| [&(b.len() as u32).to_be_bytes()[..], b].concat();
        let key = [
            &b"openssh-key-v1\0"[..],
            &s(b"none"),
            &s(b"none"),
            &s(b""),
            &1u32.to_be_bytes(),
            &s(b"pub"),
        ]
        .concat();
        let d = parse_openssh(&key).unwrap();
        assert!(!d.encrypted);
        // sha256("pub"), base64 without padding
        assert_eq!(
            d.fingerprint.as_deref(),
            Some("SHA256:ABfep3cPfs/3qzwgUGVGEp6Wveui9US7jlQU63l4YSI")
        );
        assert!(parse_openssh(b"openssh-key-v1\0\0\0").is_none());
    }
}
