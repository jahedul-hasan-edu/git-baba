//! Commit from src/main/git/GitService.ts: the staged fingerprint a review is bound to, the
//! signing choices, and the commit itself. Callers hold the repository's lock (locks.rs).

use super::history::{assert_revision, R};
use super::parsers::CommitInfo;
use super::runner::{GitError, RunOpts};
use super::service::{GitIdentity, GitService};
use serde_json::{json, Value};
use std::time::Duration;

const SAFE_DIFF: [&str; 3] = ["--no-ext-diff", "--no-textconv", "--no-color"];

/// `signingOptions(identity)`: unsigned first, then what gpg.format sets up, then GPG.
pub fn signing_options(id: &GitIdentity) -> Vec<Value> {
    let name = id.name.as_deref().unwrap_or("?");
    let email = id.email.as_deref().unwrap_or("?");
    let mut options = vec![json!({
        "method": "none",
        "label": "Git identity only (unsigned)",
        "description": format!("Commit as {name} <{email}> without a cryptographic signature."),
    })];
    // `identity.signingKey ?` and friends: an empty string counts as not set.
    let key = id.signing_key.as_deref().filter(|k| !k.is_empty());
    match id.gpg_format.as_deref() {
        Some("ssh") => options.push(json!({
            "method": "ssh",
            "label": "SSH signed commit",
            "description": match key {
                Some(k) => format!("Sign with your SSH key {k} (gpg.format=ssh)."),
                None => "Sign with the SSH key set in user.signingkey (gpg.format=ssh).".to_string(),
            },
        })),
        Some("x509") => options.push(json!({
            "method": "x509",
            "label": "X.509 signed commit",
            "description": format!("Sign with your X.509 certificate{} (gpg.format=x509).", key.map(|k| format!(" {k}")).unwrap_or_default()),
        })),
        _ => {}
    }
    let gpg_key = if id.gpg_format.as_deref().unwrap_or("openpgp") == "openpgp" {
        key
    } else {
        None
    };
    options.push(json!({
        "method": "gpg",
        "label": "GPG signed commit",
        "description": match gpg_key {
            Some(k) => format!("Sign with your GPG key {k}. GPG may ask for its passphrase in its own window."),
            None => format!(
                "Sign with your default GPG key for {} (GPG must be installed). GPG may ask for its passphrase in its own window.",
                id.email.as_deref().unwrap_or("your email")
            ),
        },
    }));
    options
}

/// `commitSigningDefault(...).method`: the repository setting, else commit.gpgsign, else unsigned.
pub fn signing_default(
    preference: Option<&str>,
    commit_gpg_sign: bool,
    signed: Option<&str>,
) -> String {
    match (preference, signed) {
        (Some("unsigned"), _) => "none".into(),
        (Some("signed"), Some(m)) => m.into(),
        (_, Some(m)) if commit_gpg_sign => m.into(),
        _ => "none".into(),
    }
}

impl GitService {
    pub async fn staged_fingerprint(&self) -> Result<String, GitError> {
        let mut args = vec!["diff", "--cached", "--raw", "-z", "--no-abbrev"];
        args.extend(SAFE_DIFF);
        self.out(&args).await
    }

    pub async fn is_on_remote(&self, oid: &str) -> R<bool> {
        assert_revision(oid)?;
        let out = self.out(&["branch", "-r", "--contains", oid]).await?;
        Ok(!crate::js::trim(&out).is_empty())
    }

    /// Commits the staged changes; the newest commit afterwards (None only if the log is empty).
    pub async fn commit(
        &self,
        message: &str,
        signing: &str,
        amend: bool,
        author: Option<(&str, &str)>,
    ) -> Result<Option<CommitInfo>, GitError> {
        let mut args: Vec<String> = match signing {
            "gpg" => vec!["-c".into(), "gpg.format=openpgp".into()],
            "ssh" => vec!["-c".into(), "gpg.format=ssh".into()],
            "x509" => vec!["-c".into(), "gpg.format=x509".into()],
            _ => vec![],
        };
        // Author/committer for this commit only (the repository's git config is not changed).
        if let Some((name, email)) = author {
            args.extend([
                "-c".into(),
                format!("user.name={name}"),
                "-c".into(),
                format!("user.email={email}"),
            ]);
        }
        // Same as `git commit -F`: keep lines starting with "#".
        args.extend(["commit", "--file=-", "--cleanup=whitespace"].map(String::from));
        args.push(
            if signing == "none" {
                "--no-gpg-sign"
            } else {
                "--gpg-sign"
            }
            .into(),
        );
        if amend {
            args.push("--amend".into());
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let opts = RunOpts {
            input: Some(message.to_string()),
            timeout: Some(Duration::from_secs(5 * 60)),
            ..Default::default()
        };
        self.git(&refs, opts).await?;
        Ok(self.log(1).await?.into_iter().next())
    }
}
