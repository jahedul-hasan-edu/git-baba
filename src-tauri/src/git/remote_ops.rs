//! Remotes, identity and change counts (GitService.ts `setIdentity`, `removeRemote`, `changeStats`).

use super::history::{app, R};
use super::push::is_valid_remote_name;
use super::runner::RunOpts;
use super::service::GitService;
use serde_json::{json, Map, Value};

const SAFE_DIFF: [&str; 3] = ["--no-ext-diff", "--no-textconv", "--no-color"];

/// `numstat -z` records → path: [added, deleted] (binary files count 0).
fn parse_numstat(out: &str) -> Value {
    let mut r = Map::new();
    for rec in out.split('\0') {
        let rec = rec.strip_prefix('\n').unwrap_or(rec);
        let mut parts = rec.splitn(3, '\t');
        let (Some(a), Some(d), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let num = |s: &str| -> Option<u64> {
            if s == "-" {
                Some(0)
            } else if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
                Some(s.parse::<f64>().unwrap_or(0.0) as u64)
            } else {
                None
            }
        };
        // `(.+)$` without the s flag: the path has no line break and is not empty.
        if path.is_empty()
            || path.contains('\n')
            || path.contains('\r')
            || path.contains('\u{2028}')
            || path.contains('\u{2029}')
        {
            continue;
        }
        if let (Some(a), Some(d)) = (num(a), num(d)) {
            r.insert(path.to_string(), json!([a, d]));
        }
    }
    Value::Object(r)
}

impl GitService {
    /// `setIdentity`: user.name / user.email of this repository only.
    pub async fn set_identity(&self, name: &str, email: &str) -> R<()> {
        self.git(
            &["config", "--local", "user.name", name],
            RunOpts::default(),
        )
        .await?;
        self.git(
            &["config", "--local", "user.email", email],
            RunOpts::default(),
        )
        .await?;
        Ok(())
    }

    /// `removeRemote`.
    pub async fn remove_remote(&self, name: &str) -> R<()> {
        if !is_valid_remote_name(name) {
            return Err(app(
                "invalid-remote",
                "Invalid Remote Name",
                format!("\"{name}\" is not a valid remote name."),
            ));
        }
        self.git(&["remote", "remove", "--", name], RunOpts::default())
            .await?;
        Ok(())
    }

    /// `changeStats`: lines added / deleted per path, staged and unstaged.
    pub async fn change_stats(&self) -> Value {
        if !self.has_head().await {
            return json!({ "staged": {}, "unstaged": {} });
        }
        let cached: Vec<&str> = [
            &["diff"][..],
            &SAFE_DIFF[..],
            &["--no-renames", "--numstat", "-z", "--cached"],
        ]
        .concat();
        let work: Vec<&str> = [
            &["diff"][..],
            &SAFE_DIFF[..],
            &["--no-renames", "--numstat", "-z"],
        ]
        .concat();
        let (st, un) = tokio::join!(
            self.git(&cached, RunOpts::default()),
            self.git(&work, RunOpts::default())
        );
        json!({ "staged": parse_numstat(&st.unwrap_or_default()), "unstaged": parse_numstat(&un.unwrap_or_default()) })
    }
}

impl GitService {
    /// `probeRemote`: whether `url` answers with the current Git setup, never prompting; Ok((branches,
    /// default branch)) or Err(the first lines git printed).
    pub async fn probe_remote(&self, url: &str) -> Result<(usize, Option<String>), String> {
        crate::git::push::validate_remote_url(url)?;
        let mut env: Vec<(String, String)> = [
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GCM_INTERACTIVE", "Never"),
            ("GIT_ASKPASS", ""),
            ("SSH_ASKPASS", ""),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        if self.get_config("core.sshCommand").await.is_none()
            && std::env::var_os("GIT_SSH").is_none()
            && std::env::var_os("GIT_SSH_COMMAND").is_none()
        {
            env.push((
                "GIT_SSH_COMMAND".into(),
                "ssh -o BatchMode=yes -o StrictHostKeyChecking=accept-new -o ConnectTimeout=10"
                    .into(),
            ));
        }
        let opts = crate::git::runner::RunOpts {
            env,
            ok_exit_codes: vec![1, 2, 128],
            timeout: Some(std::time::Duration::from_secs(20)),
            ..Default::default()
        };
        let failed = |stderr: &str| {
            let line: Vec<&str> = stderr
                .split('\n')
                .map(crate::js::trim)
                .filter(|l| !l.is_empty() && !l.to_lowercase().starts_with("warning:"))
                .take(2)
                .collect();
            if line.is_empty() {
                "The remote did not answer.".to_string()
            } else {
                line.join(" ")
            }
        };
        let (out, err) = match crate::git::runner::run_git_output(
            self.root(),
            &["ls-remote", "--symref", "--", url],
            opts,
        )
        .await
        {
            Ok(x) => x,
            Err(e) => {
                return Err(failed(if e.stderr.is_empty() {
                    &e.message
                } else {
                    &e.stderr
                }))
            }
        };
        // ok_exit_codes hides the code: an answer without refs and with an error text failed.
        if out.trim().is_empty() && err.to_lowercase().contains("fatal") {
            return Err(failed(&err));
        }
        let lines: Vec<&str> = out
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();
        let head = lines
            .iter()
            .find(|l| l.starts_with("ref: "))
            .and_then(|l| l.strip_prefix("ref: refs/heads/"))
            .and_then(|l| l.strip_suffix("\tHEAD"))
            .filter(|b| !b.chars().any(char::is_whitespace))
            .map(str::to_string);
        Ok((
            lines.iter().filter(|l| l.contains("\trefs/heads/")).count(),
            head,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::parse_numstat;
    use serde_json::json;

    #[test]
    fn parses_numstat() {
        assert_eq!(
            parse_numstat("3\t1\ta.txt\0-\t-\tbin.png\0\n2\t0\tdir/b c.rs\0"),
            json!({ "a.txt": [3, 1], "bin.png": [0, 0], "dir/b c.rs": [2, 0] })
        );
    }
}
