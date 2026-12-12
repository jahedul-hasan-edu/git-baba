//! Fetch and pull's git commands (GitService.ts: fetch, revParse, isAncestor, mergeBase,
//! mergeFastForwardOnly, merge, rebase, diffRange, nameStatus with three dots).

use super::history::{app, assert_oid, assert_revision, HistoryError, R};
use super::parsers::{parse_name_status, parse_unified_diff, FileDiff, NameStatus};
use super::push::{is_valid_remote_name, validate_remote_url};
use super::runner::{run_git_full, RunOpts};
use super::service::GitService;
use std::time::Duration;

const NETWORK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const LONG_LOCAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const SAFE_DIFF: [&str; 3] = ["--no-ext-diff", "--no-textconv", "--no-color"];

impl GitService {
    /// Fetches every branch of `remote` (through `transport_url` when the sign-in needs another URL).
    pub async fn fetch(
        &self,
        remote: &str,
        auth_env: Vec<(String, String)>,
        secrets: Vec<String>,
        transport_url: Option<&str>,
    ) -> R<()> {
        if !is_valid_remote_name(remote) {
            return Err(app(
                "invalid-remote",
                "Invalid Remote",
                "Invalid remote name.",
            ));
        }
        let opts = RunOpts {
            env: auth_env,
            secrets,
            timeout: Some(NETWORK_TIMEOUT),
            ..Default::default()
        };
        let base = [
            "fetch",
            "--progress",
            "--prune",
            "--no-recurse-submodules",
            "--",
        ];
        if let Some(t) = transport_url {
            if let Err(reason) = validate_remote_url(t) {
                return Err(app("invalid-url", "Invalid Remote URL", reason));
            }
            let refspec = format!("+refs/heads/*:refs/remotes/{remote}/*");
            let args = [&base[..], &[t, &refspec]].concat();
            self.git(&args, opts).await?;
            return Ok(());
        }
        let args = [&base[..], &[remote]].concat();
        self.git(&args, opts).await?;
        Ok(())
    }

    /// `revParse`: the commit a revision names; fails when there is none.
    pub async fn rev_parse(&self, rev: &str) -> R<String> {
        assert_revision(rev)?;
        let spec = format!("{rev}^{{commit}}");
        Ok(self
            .out(&[
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &spec,
            ])
            .await?
            .trim()
            .to_string())
    }

    pub async fn is_ancestor(&self, a: &str, b: &str) -> R<bool> {
        assert_revision(a)?;
        assert_revision(b)?;
        let opts = RunOpts {
            ok_exit_codes: vec![1],
            run_hooks: self.runs_hooks(),
            ..Default::default()
        };
        let (_, code) =
            run_git_full(self.root(), &["merge-base", "--is-ancestor", a, b], opts).await?;
        Ok(code == 0)
    }

    /// `diffRange(from, to, { threeDot })`.
    pub async fn diff_range(&self, from: &str, to: &str, three_dot: bool) -> R<Vec<FileDiff>> {
        assert_revision(from)?;
        assert_revision(to)?;
        let range = format!("{from}{}{to}", if three_dot { "..." } else { ".." });
        let args = [&["diff"][..], &SAFE_DIFF[..], &["-M", &range, "--"]].concat();
        let opts = RunOpts {
            max_buffer: Some(200 * 1024 * 1024),
            ..Default::default()
        };
        Ok(parse_unified_diff(&self.git(&args, opts).await?, None))
    }

    /// `nameStatus(from, to, true)`.
    pub async fn name_status_three_dot(&self, from: &str, to: &str) -> R<Vec<NameStatus>> {
        assert_revision(from)?;
        assert_revision(to)?;
        let range = format!("{from}...{to}");
        let args = [
            &["diff"][..],
            &SAFE_DIFF[..],
            &["--name-status", "-M", "-z", &range, "--"],
        ]
        .concat();
        Ok(parse_name_status(&self.out(&args).await?))
    }

    pub async fn merge_fast_forward_only(&self, oid: &str) -> R<()> {
        assert_oid(oid)?;
        self.out(&["merge", "--ff-only", "--no-edit", oid]).await?;
        Ok(())
    }

    /// True when the merge stopped with conflicts.
    pub async fn merge_commit(
        &self,
        oid: &str,
        message: Option<&str>,
        allow_unrelated: bool,
    ) -> R<bool> {
        assert_oid(oid)?;
        // --ff: a merge was asked for, so a user's merge.ff=only must not turn it into a refusal.
        let mut args = vec!["merge", "--no-edit", "--ff"];
        if allow_unrelated {
            args.push("--allow-unrelated-histories");
        }
        if let Some(m) = message {
            args.extend(["-m", m]);
        }
        args.push(oid);
        self.stops_with_conflicts(&args).await
    }

    /// True when the rebase stopped with conflicts.
    pub async fn rebase_onto(&self, oid: &str) -> R<bool> {
        assert_oid(oid)?;
        self.stops_with_conflicts(&["rebase", "--no-autostash", oid])
            .await
    }

    async fn stops_with_conflicts(&self, args: &[&str]) -> R<bool> {
        let opts = RunOpts {
            timeout: Some(LONG_LOCAL_TIMEOUT),
            ..Default::default()
        };
        match self.git(args, opts).await {
            Ok(_) => Ok(false),
            Err(err) => {
                if !self.status().await?.status.conflicted.is_empty() {
                    return Ok(true);
                }
                Err(HistoryError::Git(err))
            }
        }
    }
}
