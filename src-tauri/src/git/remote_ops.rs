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
