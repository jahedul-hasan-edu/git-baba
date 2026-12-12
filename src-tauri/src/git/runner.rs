//! Port of src/main/git/runner.ts: runs git with the same safety settings as the original.
//! Every call forces configuration that stops a repository from running programs
//! (fsmonitor, external diff, hooks unless enabled) and keeps output machine-readable.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone)]
pub struct GitError {
    pub exit_code: Option<i32>,
    pub stderr: String,
    pub stdout: String,
    /// `git <args>` as the original reports it (secrets redacted).
    pub command: String,
    pub message: String,
    /// Not a git failure: where the original throws a plain JS error (shown as "unexpected").
    pub unexpected: bool,
}

impl GitError {
    pub fn unexpected(message: impl Into<String>) -> Self {
        GitError {
            exit_code: None,
            stderr: String::new(),
            stdout: String::new(),
            command: String::new(),
            message: message.into(),
            unexpected: true,
        }
    }
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

#[derive(Default, Clone)]
pub struct RunOpts {
    pub env: Vec<(String, String)>,
    pub input: Option<String>,
    /// Exit codes besides 0 that are not failures.
    pub ok_exit_codes: Vec<i32>,
    pub run_hooks: bool,
    /// Defaults to 2 minutes (the original's idle timeout).
    pub timeout: Option<Duration>,
    pub max_buffer: Option<usize>,
    /// Credentials passed to this run (redacted from what an error shows).
    pub secrets: Vec<String>,
}

/// An empty directory used as core.hooksPath so repository hooks never run unless enabled.
fn empty_hooks_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join("git-baba-no-hooks");
        let _ = std::fs::create_dir_all(&d);
        d
    })
}

pub fn base_config_args(run_hooks: bool) -> Vec<String> {
    let mut args: Vec<String> = [
        "core.fsmonitor=false",
        "core.quotepath=false",
        "core.pager=cat",
        "color.ui=never",
        "diff.noprefix=false",
        "diff.mnemonicPrefix=false",
        "diff.external=",
        "protocol.ext.allow=never",
        "advice.detachedHead=false",
    ]
    .iter()
    .flat_map(|c| ["-c".to_string(), c.to_string()])
    .collect();
    if !run_hooks {
        args.push("-c".into());
        args.push(format!("core.hooksPath={}", empty_hooks_dir().display()));
    }
    args
}

fn stripped_env(key: &str) -> bool {
    const EXACT: &[&str] = &[
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_EXTERNAL_DIFF",
        "GIT_EXEC_PATH",
        "GIT_CURL_VERBOSE",
        "GIT_NAMESPACE",
        "GIT_CEILING_DIRECTORIES",
    ];
    let numbered = |prefix: &str| {
        key.strip_prefix(prefix)
            .is_some_and(|n| !n.is_empty() && n.len() <= 9 && n.bytes().all(|b| b.is_ascii_digit()))
    };
    EXACT.contains(&key)
        || numbered("GIT_CONFIG_KEY_")
        || numbered("GIT_CONFIG_VALUE_")
        || key.starts_with("GIT_TRACE")
}

pub async fn run_git(cwd: &Path, args: &[&str], opts: RunOpts) -> Result<String, GitError> {
    run_git_full(cwd, args, opts).await.map(|(out, _)| out)
}

/// `run_git` plus the exit code (non-zero only when listed in `ok_exit_codes`).
pub async fn run_git_full(
    cwd: &Path,
    args: &[&str],
    opts: RunOpts,
) -> Result<(String, i32), GitError> {
    run_git_bytes(cwd, args, opts)
        .await
        .map(|(out, code)| (String::from_utf8_lossy(&out).into_owned(), code))
}

/// `run_git` with stdout as raw bytes (the original's `raw: true`).
pub async fn run_git_bytes(
    cwd: &Path,
    args: &[&str],
    opts: RunOpts,
) -> Result<(Vec<u8>, i32), GitError> {
    run_git_raw(cwd, args, opts)
        .await
        .map(|(out, _, code)| (out, code))
}

/// stdout and stderr of a successful run (push reports what it did on stderr).
pub async fn run_git_output(
    cwd: &Path,
    args: &[&str],
    opts: RunOpts,
) -> Result<(String, String), GitError> {
    run_git_raw(cwd, args, opts)
        .await
        .map(|(out, err, _)| (String::from_utf8_lossy(&out).into_owned(), err))
}

async fn run_git_raw(
    cwd: &Path,
    args: &[&str],
    opts: RunOpts,
) -> Result<(Vec<u8>, String, i32), GitError> {
    let secrets: Vec<&str> = opts.secrets.iter().map(String::as_str).collect();
    let mut cmd = tokio::process::Command::new("git");
    cmd.args(base_config_args(opts.run_hooks))
        .args(args)
        .current_dir(cwd);
    cmd.env_clear();
    for (k, v) in std::env::vars_os() {
        if let Some(key) = k.to_str() {
            if stripped_env(key) {
                continue;
            }
        }
        cmd.env(k, v);
    }
    for (k, v) in [
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_PAGER", "cat"),
        ("GIT_EDITOR", "true"),
        ("GIT_MERGE_AUTOEDIT", "no"),
        ("LC_ALL", "C"),
        ("LANGUAGE", "C"),
    ] {
        cmd.env(k, v);
    }
    for (k, v) in &opts.env {
        cmd.env(k, v);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    let command = crate::redact::redact_secrets(&format!("git {}", args.join(" ")), &secrets);
    let mut child = cmd.spawn().map_err(|e| GitError {
        exit_code: None,
        stderr: e.to_string(),
        stdout: String::new(),
        command: command.clone(),
        unexpected: false,
        message: if e.kind() == std::io::ErrorKind::NotFound {
            "Git is not installed or not on PATH".into()
        } else {
            "Git could not be started".into()
        },
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        if let Some(input) = &opts.input {
            let _ = stdin.write_all(input.as_bytes()).await;
        }
        // Dropping closes stdin, like child.stdin.end().
    }
    let timeout = opts.timeout.unwrap_or(Duration::from_secs(120));
    let out = match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(r) => r.map_err(|e| GitError {
            exit_code: None,
            stderr: e.to_string(),
            stdout: String::new(),
            command: command.clone(),
            unexpected: false,
            message: "Git could not be started".into(),
        })?,
        Err(_) => {
            return Err(GitError {
                exit_code: None,
                stderr: String::new(),
                stdout: String::new(),
                command,
                unexpected: false,
                message: "Git operation timed out".into(),
            })
        }
    };
    let max = opts.max_buffer.unwrap_or(64 * 1024 * 1024);
    if out.stdout.len() > max {
        return Err(GitError {
            exit_code: out.status.code(),
            stderr: crate::redact::redact_secrets(&String::from_utf8_lossy(&out.stderr), &secrets),
            stdout: String::new(),
            command,
            unexpected: false,
            message: "Git output was too large to display".into(),
        });
    }
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let code = out.status.code().unwrap_or(-1);
    if code != 0 && !opts.ok_exit_codes.contains(&code) {
        // The original's message: the last line of the trimmed stderr.
        let last = crate::js::trim(&stderr)
            .split('\n')
            .next_back()
            .unwrap_or("")
            .to_string();
        let message = if last.is_empty() {
            format!("git exited with code {code}")
        } else {
            last
        };
        return Err(GitError {
            exit_code: Some(code),
            stderr: crate::redact::redact_secrets(&stderr, &secrets),
            stdout: crate::redact::redact_secrets(&stdout, &secrets),
            command,
            message,
            unexpected: false,
        });
    }
    Ok((out.stdout, stderr, code))
}
