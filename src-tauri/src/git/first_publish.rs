//! A repository's first meeting with its new remote: what the remote has already, which branch is
//! the default one here, a first commit when there is none, or starting from the remote's branch.

use super::branches::is_valid_branch_name;
use super::history::{app, R};
use super::push::validate_remote_url;
use super::runner::RunOpts;
use super::service::GitService;
use crate::js;
use std::time::Duration;

/// The branches of a remote, each with the commit it is at.
#[derive(Default, Debug, PartialEq)]
pub struct RemoteHeads {
    pub branches: Vec<(String, String)>,
    /// What the remote's HEAD points to.
    pub default: Option<String>,
}

fn parse_heads(out: &str) -> RemoteHeads {
    let mut heads = RemoteHeads::default();
    for l in out.lines().map(js::trim) {
        if let Some(b) = l
            .strip_prefix("ref: refs/heads/")
            .and_then(|l| l.strip_suffix("\tHEAD"))
        {
            heads.default = Some(b.to_string());
        } else if let Some((oid, b)) = l.split_once("\trefs/heads/") {
            heads.branches.push((b.to_string(), oid.to_string()));
        }
    }
    heads
}

impl GitService {
    pub async fn remote_heads(
        &self,
        url: &str,
        auth_env: Vec<(String, String)>,
        secrets: Vec<String>,
    ) -> R<RemoteHeads> {
        if let Err(reason) = validate_remote_url(url) {
            return Err(app("invalid-url", "Invalid Remote URL", reason));
        }
        let opts = RunOpts {
            env: auth_env,
            secrets,
            timeout: Some(Duration::from_secs(120)),
            ..Default::default()
        };
        let args = ["ls-remote", "--symref", "--", url, "HEAD", "refs/heads/*"];
        Ok(parse_heads(&self.git(&args, opts).await?))
    }

    /// The default branch among the local ones that have commits: git's own setting, main, master,
    /// else the current branch, else the only one.
    pub async fn default_local_branch(&self) -> R<Option<String>> {
        let out = self
            .out(&["for-each-ref", "--format=%(refname:lstrip=2)", "refs/heads"])
            .await?;
        let names: Vec<&str> = out
            .lines()
            .map(js::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let usual = self.get_config("init.defaultBranch").await;
        let current = self.status().await?.status.branch;
        let found = [
            usual.as_deref(),
            Some("main"),
            Some("master"),
            current.as_deref(),
        ]
        .into_iter()
        .flatten()
        .find(|b| names.contains(b));
        let only = (names.len() == 1).then(|| names[0]);
        Ok(found.or(only).map(str::to_string))
    }

    /// An empty first commit on `branch`, which has none. Files stay as they are, staged ones too:
    /// nothing is sent that the user did not commit.
    pub async fn first_commit(&self, branch: &str, name: &str, email: &str) -> R<String> {
        if !is_valid_branch_name(branch) {
            return Err(app(
                "invalid-branch",
                "Invalid Branch",
                "Invalid branch name.",
            ));
        }
        let as_author = ["AUTHOR", "COMMITTER"]
            .iter()
            .flat_map(|w| {
                [
                    (format!("GIT_{w}_NAME"), name.to_string()),
                    (format!("GIT_{w}_EMAIL"), email.to_string()),
                ]
            })
            .collect();
        // Written, not only known by its id: a push has to send it.
        let tree = self.out(&["mktree"]).await?;
        let opts = RunOpts {
            env: as_author,
            ..Default::default()
        };
        let commit = ["commit-tree", js::trim(&tree), "-m", "Initial commit"];
        let oid = js::trim(&self.git(&commit, opts).await?).to_string();
        // The empty old value: only when the branch still has no commit.
        self.out(&["update-ref", &format!("refs/heads/{branch}"), &oid, ""])
            .await?;
        Ok(oid)
    }

    /// `refs/remotes/<remote>/HEAD`, which a clone sets too: the remote's default branch.
    pub async fn set_remote_default(&self, remote: &str, branch: &str) -> R<()> {
        let head = format!("refs/remotes/{remote}/HEAD");
        let to = format!("refs/remotes/{remote}/{branch}");
        self.out(&["symbolic-ref", &head, &to]).await?;
        Ok(())
    }

    pub async fn track(&self, remote: &str, branch: &str) -> R<()> {
        let up = format!("--set-upstream-to={remote}/{branch}");
        self.out(&["branch", &up, "--", branch]).await?;
        Ok(())
    }

    /// A repository without commits continues from the fetched `<remote>/<branch>`. Files that are
    /// here stay as they are (a different one shows as changed); the others are written.
    pub async fn start_from_remote(
        &self,
        remote: &str,
        branch: &str,
        auth_env: Vec<(String, String)>,
        secrets: Vec<String>,
    ) -> R<()> {
        if !is_valid_branch_name(branch) {
            return Err(app(
                "invalid-branch",
                "Invalid Branch",
                "Invalid branch name.",
            ));
        }
        let local = format!("refs/heads/{branch}");
        let theirs = format!("refs/remotes/{remote}/{branch}");
        self.out(&["update-ref", &local, &theirs, ""]).await?;
        self.out(&["symbolic-ref", "HEAD", &local]).await?;
        self.out(&["read-tree", "HEAD"]).await?;
        let missing = self.out(&["ls-files", "--deleted", "-z"]).await?;
        let opts = RunOpts {
            env: auth_env,
            secrets,
            input: Some(missing),
            timeout: Some(Duration::from_secs(10 * 60)),
            ..Default::default()
        };
        self.git(&["checkout-index", "-z", "--stdin"], opts).await?;
        self.track(remote, branch).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heads_of_a_remote() {
        let h = parse_heads(
            "ref: refs/heads/main\tHEAD\naaa\tHEAD\nbbb\trefs/heads/feature/x\naaa\trefs/heads/main\n",
        );
        assert_eq!(h.default.as_deref(), Some("main"));
        let all = [("feature/x", "bbb"), ("main", "aaa")];
        assert_eq!(h.branches, all.map(|(b, o)| (b.to_string(), o.to_string())));
        assert_eq!(parse_heads(""), RemoteHeads::default());
    }
}
