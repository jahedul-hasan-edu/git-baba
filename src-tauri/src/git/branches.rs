//! Branch writes from src/main/git/GitService.ts: create (with what happens to local changes),
//! rename (unpublished only), switch, delete. Callers hold the repository's lock (locks.rs).

use super::history::{app, assert_oid, assert_revision, HistoryError, R};
use super::runner::RunOpts;
use super::service::GitService;

/// `isValidBranchName` (src/main/util/validate.ts): the important parts of
/// `git check-ref-format --branch`, plus no leading "-".
pub fn is_valid_branch_name(name: &str) -> bool {
    if name.is_empty() || name.encode_utf16().count() > 255 {
        return false;
    }
    if name.starts_with('-') || name.starts_with('/') || name.ends_with('/') || name.ends_with('.')
    {
        return false;
    }
    if name == "@" || name.contains("..") || name.contains("@{") || name.contains("//") {
        return false;
    }
    if name.ends_with(".lock")
        || name
            .split('/')
            .any(|p| p.starts_with('.') || p.ends_with(".lock"))
    {
        return false;
    }
    !name
        .chars()
        .any(|c| c <= ' ' || c == '\u{7f}' || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\'))
}

fn invalid_branch(n: &str) -> HistoryError {
    app(
        "invalid-branch",
        "Invalid Branch Name",
        format!("\"{n}\" is not a valid branch name."),
    )
}

/// `branchClashError(name, clash)`: branch names work like folders.
pub(crate) fn branch_clash_error(name: &str, clash: &str) -> HistoryError {
    let parent = name.starts_with(&format!("{clash}/"));
    let message = if parent {
        let suggestion = format!("{clash}-{}", name[clash.len() + 1..].replace('/', "-"));
        format!("A branch named \"{clash}\" already exists, so Git cannot also create \"{name}\" inside it (branch names work like folders). Try \"{suggestion}\" instead. Nothing was changed.")
    } else {
        format!("Branches such as \"{clash}\" already use \"{name}/\" as a folder, so Git cannot create a branch named \"{name}\". Choose another name. Nothing was changed.")
    };
    app("branch-name-clash", "Branch Name Not Possible", message)
}

impl GitService {
    /// The existing branch that blocks `name` ("a" blocks "a/b", and "a/b" blocks "a"), or None.
    pub async fn branch_name_clash(&self, name: &str) -> R<Option<String>> {
        let parts: Vec<&str> = name.split('/').collect();
        for i in 1..parts.len() {
            let prefix = parts[..i].join("/");
            if self
                .try_rev_parse(&format!("refs/heads/{prefix}"))
                .await
                .is_some()
            {
                return Ok(Some(prefix));
            }
        }
        let below_ref = format!("refs/heads/{name}/");
        let below = self
            .out(&[
                "for-each-ref",
                "--count=1",
                "--format=%(refname:short)",
                &below_ref,
            ])
            .await?;
        let below = crate::js::trim(&below);
        Ok((!below.is_empty()).then(|| below.to_string()))
    }

    pub async fn create_branch(&self, name: &str, start: Option<&str>, switch_to: bool) -> R<()> {
        if !is_valid_branch_name(name) {
            return Err(invalid_branch(name));
        }
        if let Some(s) = start {
            assert_revision(s)?;
        }
        if let Some(clash) = self.branch_name_clash(name).await? {
            return Err(branch_clash_error(name, &clash));
        }
        // --no-track: a branch started from origin/main must not track main.
        let mut args = if switch_to {
            vec!["switch", "--no-track", "-c", name]
        } else {
            vec!["branch", "--no-track", "--", name]
        };
        args.extend(start);
        self.git(&args, RunOpts::default()).await?;
        Ok(())
    }

    pub(crate) async fn stash_all(&self, message: &str) -> R<String> {
        let before = self.try_rev_parse("refs/stash").await;
        self.git(
            &["stash", "push", "--include-untracked", "-m", message],
            RunOpts::default(),
        )
        .await?;
        let after = self.try_rev_parse("refs/stash").await;
        match after {
            Some(a) if Some(&a) != before.as_ref() => Ok(a),
            _ => Err(app(
                "stash-failed",
                "Nothing Was Stashed",
                "Git did not create a stash for your changes.",
            )),
        }
    }

    /// Applies a stash by commit id; true when it stopped with conflicts (the stash is kept).
    pub(crate) async fn stash_apply_commit(&self, oid: &str) -> R<bool> {
        assert_oid(oid)?;
        match self.git(&["stash", "apply", oid], RunOpts::default()).await {
            Ok(_) => Ok(false),
            Err(e) => {
                if !self.status().await?.status.conflicted.is_empty() {
                    Ok(true)
                } else {
                    Err(e.into())
                }
            }
        }
    }

    pub(crate) async fn stash_drop_commit(&self, oid: &str) -> R<bool> {
        assert_oid(oid)?;
        let opts = RunOpts {
            ok_exit_codes: vec![1],
            ..Default::default()
        };
        let (out, _) = self
            .git_full(&["stash", "list", "--format=%H"], opts)
            .await?;
        let Some(i) = out.split('\n').map(crate::js::trim).position(|l| l == oid) else {
            return Ok(false);
        };
        let at = format!("stash@{{{i}}}");
        self.git(&["stash", "drop", &at], RunOpts::default())
            .await?;
        Ok(true)
    }

    /// Creates a branch; local changes come along (carry), are stashed first (stash), or stay
    /// (leave: the folder does not switch). Returns the stash message when changes were stashed.
    pub async fn create_branch_with_changes(
        &self,
        name: &str,
        start: Option<&str>,
        changes: &str,
        from: &str,
    ) -> R<Option<String>> {
        if changes == "leave" {
            self.create_branch(name, start, false).await?;
            return Ok(None);
        }
        if changes == "carry" {
            self.create_branch(name, start, true).await?;
            return Ok(None);
        }
        let st = self.status().await?.status;
        if st.staged.len() + st.unstaged.len() + st.untracked.len() == 0 {
            self.create_branch(name, start, true).await?;
            return Ok(None);
        }
        let message = format!("Git Baba: changes left on {from} when {name} was created");
        let oid = self.stash_all(&message).await?;
        if let Err(err) = self.create_branch(name, start, true).await {
            // A failed switch puts the stashed changes back.
            if !self.stash_apply_commit(&oid).await? {
                self.stash_drop_commit(&oid).await?;
            }
            return Err(err);
        }
        Ok(Some(message))
    }

    /// Renames a local branch that is not on any remote yet.
    pub async fn rename_branch(&self, old: &str, new: &str) -> R<()> {
        for n in [old, new] {
            if !is_valid_branch_name(n) {
                return Err(invalid_branch(n));
            }
        }
        if self
            .try_rev_parse(&format!("refs/heads/{old}"))
            .await
            .is_none()
        {
            return Err(app(
                "invalid-branch",
                "Branch Not Found",
                format!("There is no local branch {old}."),
            ));
        }
        if self
            .try_rev_parse(&format!("refs/heads/{new}"))
            .await
            .is_some()
        {
            return Err(app(
                "branch-exists",
                "Branch Exists",
                format!("A branch named {new} already exists."),
            ));
        }
        let head_ref = format!("refs/heads/{old}");
        let upstream = self
            .out(&["for-each-ref", "--format=%(upstream:short)", &head_ref])
            .await?;
        let upstream = crate::js::trim(&upstream).to_string();
        let remotes = self
            .out(&["for-each-ref", "--format=%(refname:short)", "refs/remotes"])
            .await?;
        let on_remote = remotes
            .split('\n')
            .filter(|r| !r.is_empty() && !r.ends_with("/HEAD"))
            // r.slice(r.indexOf('/') + 1): the name after the remote (whole name when there is no '/').
            .find(|r| r.find('/').map_or(*r, |i| &r[i + 1..]) == old);
        if !upstream.is_empty() || on_remote.is_some() {
            let where_ = if upstream.is_empty() {
                on_remote.unwrap_or("")
            } else {
                upstream.as_str()
            };
            return Err(app(
                "branch-published",
                "Branch Is Published",
                format!("{old} already exists on the remote ({where_}). Renaming it here would leave the remote branch behind and break tracking, so only unpublished branches can be renamed."),
            ));
        }
        self.git(&["branch", "-m", "--", old, new], RunOpts::default())
            .await?;
        Ok(())
    }

    pub async fn switch_branch(&self, name: &str) -> R<()> {
        if !is_valid_branch_name(name) {
            return Err(invalid_branch(name));
        }
        // No --discard-changes / --force: git refuses if local changes would be lost.
        self.git(&["switch", name], RunOpts::default()).await?;
        Ok(())
    }

    pub async fn delete_branch(&self, name: &str, force: bool) -> R<()> {
        if !is_valid_branch_name(name) {
            return Err(invalid_branch(name));
        }
        self.git(
            &["branch", if force { "-D" } else { "-d" }, "--", name],
            RunOpts::default(),
        )
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::is_valid_branch_name as ok;

    #[test]
    fn branch_names() {
        for good in ["main", "feature/login", "a-b_c.d", "ünï"] {
            assert!(ok(good), "{good}");
        }
        for bad in [
            "", "-x", "/x", "x/", "x.", "@", "a..b", "a@{b", "a//b", "x.lock", "a/.b", "a b",
            "a~b", "a\u{7f}",
        ] {
            assert!(!ok(bad), "{bad:?}");
        }
    }
}
