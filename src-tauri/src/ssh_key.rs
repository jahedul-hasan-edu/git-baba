//! SSH keys on this computer (src/main/git/sshKeys.ts): whether a private key file is passphrase
//! protected and its SHA256 fingerprint (`inspectSshKey`, OpenSSH format only, never beyond the
//! public part), public key lines (`parsePublicKey`), the private key that belongs to a public key
//! (`findPrivateKeyFor`), the keys in ~/.ssh (`listLocalPublicKeys`) and ssh-keygen (generate a
//! key, check a passphrase). Files are only read, except a newly generated key.

use base64::Engine;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

const MAX_KEY_FILE: u64 = 64 * 1024;

pub struct KeyDetails {
    pub encrypted: bool,
    pub fingerprint: Option<String>,
}

/// Why `inspectSshKey` threw.
#[derive(Debug, PartialEq)]
pub enum KeyError {
    /// The file does not exist (ssh-key-missing).
    Missing,
    /// Not a file, too large, or no private key in it (ssh-key-invalid, "Not an SSH Private Key").
    NotAKey,
    /// A PuTTY .ppk file (ssh-key-putty).
    Putty,
    /// An OpenSSH key that cannot be read (ssh-key-invalid, "Invalid SSH Key").
    Damaged,
}

/// None wherever the original throws (missing, not a key, PuTTY, damaged).
pub fn inspect(file: &Path) -> Option<KeyDetails> {
    inspect_checked(file).ok()
}

/// `inspectSshKey`, with the reason it throws.
pub fn inspect_checked(file: &Path) -> Result<KeyDetails, KeyError> {
    let meta = std::fs::metadata(file).map_err(|_| KeyError::Missing)?;
    if !meta.is_file() || meta.len() > MAX_KEY_FILE {
        return Err(KeyError::NotAKey);
    }
    let text =
        String::from_utf8_lossy(&std::fs::read(file).map_err(|_| KeyError::NotAKey)?).into_owned();
    if text
        .split('\n')
        .any(|l| l.starts_with("PuTTY-User-Key-File"))
    {
        return Err(KeyError::Putty);
    }
    const BEGIN: &str = "-----BEGIN OPENSSH PRIVATE KEY-----";
    const END: &str = "-----END OPENSSH PRIVATE KEY-----";
    if let Some(b) = text.find(BEGIN) {
        if let Some(e) = text[b + BEGIN.len()..].find(END) {
            return parse_openssh(&decode_lenient(&text[b + BEGIN.len()..b + BEGIN.len() + e]))
                .ok_or(KeyError::Damaged);
        }
    }
    let pem = regex::Regex::new(r"-----BEGIN (RSA |EC |DSA )?PRIVATE KEY-----").unwrap();
    if pem.is_match(&text) {
        let enc = regex::Regex::new(r"Proc-Type:\s*4,ENCRYPTED").unwrap();
        return Ok(KeyDetails {
            encrypted: enc.is_match(&text),
            fingerprint: None,
        });
    }
    if text.contains("-----BEGIN ENCRYPTED PRIVATE KEY-----") {
        return Ok(KeyDetails {
            encrypted: true,
            fingerprint: None,
        });
    }
    Err(KeyError::NotAKey)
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

// ---------------------------------------------------------------------------
// Public keys → matching private key
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedPublicKey {
    pub key_type: String,
    pub fingerprint: String,
    pub comment: String,
}

/// Why `parsePublicKey` threw.
#[derive(Debug, PartialEq)]
pub enum PublicKeyError {
    /// ssh-public-key-invalid
    Invalid,
    /// ssh-private-pasted: the text is a private key.
    PrivatePasted,
}

const KEY_TYPES: &str = r"^(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp(256|384|521)|sk-ssh-ed25519@openssh\.com|sk-ecdsa-sha2-nistp256@openssh\.com|ssh-dss)$";

fn fingerprint_of(blob: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(blob));
    format!("SHA256:{}", b64.trim_end_matches('='))
}

/// JS `String.prototype.trim` (whitespace, line terminators and the BOM).
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| crate::js::is_js_space(c))
}

/// `parsePublicKey`: an OpenSSH public key line such as "ssh-ed25519 AAAAC3Nz… you@host".
pub fn parse_public_key(text: &str) -> Result<ParsedPublicKey, PublicKeyError> {
    let trimmed = js_trim(text);
    let line = trimmed
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .find(|l| !js_trim(l).is_empty() && !l.starts_with('#'))
        .unwrap_or("");
    let mut words = js_trim(line)
        .split(|c: char| crate::js::is_js_space(c))
        .filter(|w| !w.is_empty());
    let key_type = words.next().unwrap_or("");
    let b64 = words.next().unwrap_or("");
    let comment = words.collect::<Vec<_>>().join(" ");
    let b64_ok = regex::Regex::new(r"^[A-Za-z0-9+/]+={0,3}$").unwrap();
    let types = regex::Regex::new(KEY_TYPES).unwrap();
    if key_type.is_empty() || b64.is_empty() || !types.is_match(key_type) || !b64_ok.is_match(b64) {
        if text.contains("PRIVATE KEY") {
            return Err(PublicKeyError::PrivatePasted);
        }
        return Err(PublicKeyError::Invalid);
    }
    let blob = decode_lenient(b64);
    // The blob starts with the key type as an SSH string; make sure it matches.
    if blob.len() < 4 {
        return Err(PublicKeyError::Invalid);
    }
    let n = u32::from_be_bytes(blob[..4].try_into().unwrap()) as usize;
    let named: String = blob[4..4usize.saturating_add(n).min(blob.len())]
        .iter()
        .map(|&b| b as char)
        .collect();
    if named != key_type {
        return Err(PublicKeyError::Invalid);
    }
    Ok(ParsedPublicKey {
        key_type: key_type.to_string(),
        fingerprint: fingerprint_of(&blob),
        comment,
    })
}

/// Fingerprint of a private key file: from the key itself (OpenSSH format) or its .pub companion.
fn private_key_fingerprint(file: &str) -> Option<String> {
    let d = inspect_checked(Path::new(file)).ok()?;
    if let Some(f) = d.fingerprint {
        return Some(f);
    }
    let text = String::from_utf8_lossy(&std::fs::read(format!("{file}.pub")).ok()?).into_owned();
    parse_public_key(&text).ok().map(|p| p.fingerprint)
}

/// The user's home folder, as Node's `os.homedir()` reads it.
pub fn real_home() -> String {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var(var).unwrap_or_default()
}

/// `path.join(dir, name)`: on Windows every separator becomes a backslash.
pub fn join(dir: &str, name: &str) -> String {
    if cfg!(windows) {
        let d = dir.replace('/', "\\");
        format!("{}\\{name}", d.trim_end_matches('\\'))
    } else {
        Path::new(dir).join(name).to_string_lossy().into_owned()
    }
}

/// `path.basename(p)` (both separators on Windows).
pub fn basename(p: &str) -> String {
    let seps: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    let t = p.trim_end_matches(seps);
    t.rsplit(seps).next().unwrap_or("").to_string()
}

/// Names in `dir`, in the order the system lists them (like `fs.readdirSync`).
fn read_names(dir: &str) -> Option<Vec<String>> {
    let rd = std::fs::read_dir(dir).ok()?;
    Some(
        rd.filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect(),
    )
}

fn is_file(p: &str) -> bool {
    std::fs::metadata(p).map(|m| m.is_file()).unwrap_or(false)
}

/// `findPrivateKeyFor`: the private key on this computer that belongs to a public key. Looks next
/// to the .pub file first (if one was loaded), then in `ssh_dir`.
pub fn find_private_key_for(
    fingerprint: &str,
    pub_file_path: Option<&str>,
    ssh_dir: &str,
) -> Option<String> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(p) = pub_file_path.and_then(|p| p.strip_suffix(".pub")) {
        candidates.push(p.to_string());
    }
    let skip = regex::Regex::new(r"^(known_hosts|config|authorized_keys|environment)").unwrap();
    for name in read_names(ssh_dir).unwrap_or_default() {
        if name.ends_with(".pub") || skip.is_match(&name) {
            continue;
        }
        candidates.push(join(ssh_dir, &name));
    }
    candidates
        .into_iter()
        .filter(|f| is_file(f))
        .find(|f| private_key_fingerprint(f).as_deref() == Some(fingerprint))
}

pub struct LocalKey {
    pub pub_path: String,
    pub private_path: Option<String>,
    pub public_key: String,
    pub parsed: ParsedPublicKey,
}

/// `listLocalPublicKeys`: public keys in `dir` with the private key that sits next to each.
pub fn list_local_public_keys(dir: &str) -> Vec<LocalKey> {
    let Some(mut names) = read_names(dir) else {
        return Vec::new();
    };
    names.retain(|n| n.ends_with(".pub"));
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let mut out = Vec::new();
    for name in names {
        let pub_path = join(dir, &name);
        let Ok(meta) = std::fs::metadata(&pub_path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > 16_384 {
            continue;
        }
        let Ok(bytes) = std::fs::read(&pub_path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let public_key = js_trim(&text).to_string();
        let Ok(parsed) = parse_public_key(&public_key) else {
            continue;
        };
        let private = pub_path[..pub_path.len() - 4].to_string();
        let private_path = (Path::new(&private).exists()
            && private_key_fingerprint(&private).as_deref() == Some(parsed.fingerprint.as_str()))
        .then_some(private);
        let first = public_key.split('\n').next().unwrap_or("");
        out.push(LocalKey {
            pub_path,
            private_path,
            public_key: first.strip_suffix('\r').unwrap_or(first).to_string(),
            parsed,
        });
    }
    out
}

// ---------------------------------------------------------------------------
// ssh-keygen
// ---------------------------------------------------------------------------

/// `git --exec-path`, asked once (the original asks at start-up).
pub async fn git_exec_path() -> Option<String> {
    static PATH: tokio::sync::OnceCell<Option<String>> = tokio::sync::OnceCell::const_new();
    PATH.get_or_init(|| async {
        let cwd = std::env::current_dir().ok()?;
        crate::git::runner::run_git(&cwd, &["--exec-path"], Default::default())
            .await
            .ok()
            .map(|s| s.trim().to_string())
    })
    .await
    .clone()
}

/// `path.resolve(execPath, '..', '..', '..', 'usr', 'bin', name)`, when that file exists.
pub fn next_to_git(exec_path: &str, name: &str) -> Option<String> {
    let mut p = PathBuf::from(exec_path.replace('/', std::path::MAIN_SEPARATOR_STR));
    for _ in 0..3 {
        p = p.parent()?.to_path_buf();
    }
    let c = p.join("usr").join("bin").join(name);
    c.exists().then(|| c.to_string_lossy().into_owned())
}

/// `sshKeygenBinary`: the ssh-keygen that ships with Git for Windows, else the one on PATH.
pub async fn keygen_binary() -> String {
    if cfg!(windows) {
        if let Some(c) = git_exec_path()
            .await
            .and_then(|e| next_to_git(&e, "ssh-keygen.exe"))
        {
            return c;
        }
    }
    "ssh-keygen".into()
}

/// Forward slashes work for both the MSYS ssh shipped with Git for Windows and POSIX ssh.
pub fn to_ssh_path(p: &str) -> String {
    p.replace('\\', "/")
}

/// `getAskpassScript`: a helper that answers ssh / ssh-keygen *passphrase* prompts from an
/// environment variable of that one process. It holds no secret and refuses every other prompt.
fn askpass_script() -> Option<String> {
    static FILE: OnceLock<Option<String>> = OnceLock::new();
    FILE.get_or_init(|| {
        let mut rnd = [0u8; 6];
        getrandom::getrandom(&mut rnd).ok()?;
        let suffix: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
        let dir = std::env::temp_dir().join(format!("git-baba-askpass-{suffix}"));
        std::fs::create_dir_all(&dir).ok()?;
        let file = dir.join("askpass.sh");
        std::fs::write(
            &file,
            "#!/bin/sh\ncase \"$1\" in\n  *assphrase*) printf '%s\\n' \"$GG_SSH_PASSPHRASE\" ;;\n  *) exit 1 ;;\nesac\n",
        )
        .ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).ok()?;
        }
        Some(file.to_string_lossy().into_owned())
    })
    .clone()
}

/// `passphraseEnv`: makes ssh / ssh-keygen read the passphrase from the askpass helper.
pub fn passphrase_env(passphrase: &str) -> Vec<(String, String)> {
    vec![
        (
            "SSH_ASKPASS".into(),
            to_ssh_path(&askpass_script().unwrap_or_default()),
        ),
        ("SSH_ASKPASS_REQUIRE".into(), "force".into()),
        (
            "DISPLAY".into(),
            std::env::var("DISPLAY")
                .ok()
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| ":0".into()),
        ),
        ("GG_SSH_PASSPHRASE".into(), passphrase.into()),
    ]
}

pub fn command(bin: &str, args: &[&str], env: &[(String, String)]) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd.kill_on_drop(true);
    cmd
}

/// Node's message for a program that could not be started ("spawn ssh-keygen ENOENT").
pub fn spawn_error(e: &std::io::Error, bin: &str) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        format!("spawn {bin} ENOENT")
    } else {
        e.to_string()
    }
}

/// `verifySshPassphrase`: asks ssh-keygen to derive the public key (decrypts locally, no network).
pub async fn verify_passphrase(key_path: &str, passphrase: &str, env: &[(String, String)]) -> bool {
    let mut all = env.to_vec();
    all.extend(passphrase_env(passphrase));
    let path = to_ssh_path(key_path);
    let mut cmd = command(&keygen_binary().await, &["-y", "-f", &path], &all);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return true; // ssh-keygen unavailable: let the real operation report problems
    };
    match tokio::time::timeout(Duration::from_secs(15), child.wait()).await {
        Ok(Ok(st)) => st.success(),
        _ => {
            let _ = child.kill().await;
            false
        }
    }
}

/// Why `generateSshKey` failed.
#[derive(Debug)]
pub enum GenerateError {
    /// ssh-key-exists
    Exists,
    /// ssh-keygen-failed, with the detail for Technical Details.
    Failed(String),
}

/// `generateSshKey`: a new key pair. The passphrase reaches ssh-keygen through the askpass helper,
/// never on the command line. Existing files are never overwritten.
pub async fn generate(
    key_type: &str,
    file: &str,
    comment: &str,
    passphrase: &str,
    env: &[(String, String)],
) -> Result<(), GenerateError> {
    let pubf = format!("{file}.pub");
    if Path::new(file).exists() || Path::new(&pubf).exists() {
        return Err(GenerateError::Exists);
    }
    if let Some(dir) = Path::new(file).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let path = to_ssh_path(file);
    let mut args: Vec<&str> = vec!["-q", "-t", key_type];
    if key_type == "rsa" {
        args.extend(["-b", "4096"]);
    }
    if key_type == "ecdsa" {
        args.extend(["-b", "521"]);
    }
    args.extend(["-C", comment, "-f", &path]);
    if passphrase.is_empty() {
        args.extend(["-N", ""]);
    }
    let mut all = env.to_vec();
    if !passphrase.is_empty() {
        all.extend(passphrase_env(passphrase));
    }
    let fail = |detail: String| {
        // Like the original's `detail.replace(passphrase, '***')`: the first occurrence.
        let shown = if passphrase.is_empty() {
            detail
        } else {
            detail.replacen(passphrase, "***", 1)
        };
        GenerateError::Failed(shown)
    };
    let mut cmd = command(&keygen_binary().await, &args, &all);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Err(fail(spawn_error(&e, &keygen_binary().await))),
    };
    let out = match tokio::time::timeout(Duration::from_secs(60), child.wait_with_output()).await {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => return Err(fail(e.to_string())),
        Err(_) => return Err(fail("exit code null".into())),
    };
    let mut stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if stderr.len() > 4000 {
        stderr = crate::js::slice_utf16(&stderr, 4000);
    }
    if out.status.success() && Path::new(file).exists() && Path::new(&pubf).exists() {
        return Ok(());
    }
    Err(fail(if stderr.is_empty() {
        format!(
            "exit code {}",
            out.status
                .code()
                .map_or("null".to_string(), |c| c.to_string())
        )
    } else {
        stderr
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn parses_public_keys() {
        // ssh-ed25519 with a 32-byte zero key.
        let blob = [
            &11u32.to_be_bytes()[..],
            b"ssh-ed25519",
            &32u32.to_be_bytes(),
            &[0u8; 32],
        ]
        .concat();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&blob);
        let p =
            parse_public_key(&format!("# comment\n\n  ssh-ed25519 {b64} me@host  two\n")).unwrap();
        assert_eq!(p.key_type, "ssh-ed25519");
        assert_eq!(p.comment, "me@host two");
        assert_eq!(p.fingerprint, fingerprint_of(&blob));
        assert_eq!(
            parse_public_key(&format!("ssh-rsa {b64}")),
            Err(PublicKeyError::Invalid)
        );
        assert_eq!(
            parse_public_key("-----BEGIN OPENSSH PRIVATE KEY-----"),
            Err(PublicKeyError::PrivatePasted)
        );
        assert_eq!(parse_public_key(""), Err(PublicKeyError::Invalid));
    }

    #[test]
    fn node_paths() {
        assert_eq!(
            basename("C:\\a\\b.pub"),
            if cfg!(windows) {
                "b.pub"
            } else {
                "C:\\a\\b.pub"
            }
        );
        assert_eq!(basename("/x/y/"), "y");
    }
}
