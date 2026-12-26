//! Port of src/main/git/errors.ts (friendlyFromGitOutput, the GitCommandError branch of
//! toFriendlyError) and of operationName in src/main/ipc/register.ts.
//!
//! The patterns are the original's, written with JS's `.` and `\S` (see `js_regex`). One known
//! difference: Rust's case-insensitive matching also folds a few non-ASCII letters (such as the
//! Kelvin sign) that JS's non-Unicode /i does not; git's messages are ASCII.

use super::runner::GitError;
use crate::js::{JS_DOT, JS_SPACE_CLASS};
use crate::redact::redact_secrets;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};

/// A JS regex source with the `i` flag, as a Rust regex: unescaped `.` and `\S` / `\s` get JS's meaning.
fn js_regex(src: &str) -> Regex {
    let mut out = String::from("(?i)");
    let mut chars = src.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('S') => out.push_str(&format!("[^{JS_SPACE_CLASS}]")),
                Some('s') => out.push_str(&format!("[{JS_SPACE_CLASS}]")),
                Some(n) => {
                    out.push('\\');
                    out.push(n);
                }
                None => out.push('\\'),
            },
            '.' => out.push_str(JS_DOT),
            c => out.push(c),
        }
    }
    Regex::new(&out).expect("valid pattern")
}

struct Rule {
    test: Regex,
    code: &'static str,
    title: &'static str,
    /// `{op}` is replaced by the operation name.
    message: &'static str,
    reasons: &'static [&'static str],
    actions: &'static [&'static str],
}

macro_rules! rule {
    ($test:expr, $code:expr, $title:expr, $message:expr, [$($r:expr),* $(,)?], [$($a:expr),* $(,)?]) => {
        Rule { test: js_regex($test), code: $code, title: $title, message: $message, reasons: &[$($r),*], actions: &[$($a),*] }
    };
}

static RULES: Lazy<Vec<Rule>> = Lazy::new(|| {
    vec![
        rule!(
            r"refusing to allow .+ to create or update workflow",
            "workflow-permission",
            "Workflow Files Need More Access",
            "GitHub refused the push: it changes a file in .github/workflows, and this sign-in may not do that. Nothing was changed on GitHub.",
            [
                "Account: sign in again in Accounts, which now asks GitHub for workflow access",
                "GitHub App: give it the \"Workflows: Read and write\" permission on GitHub",
                "An SSH key of the account needs no extra access",
            ],
            ["review-auth"]
        ),
        rule!(
            r"Host key verification failed|REMOTE HOST IDENTIFICATION HAS CHANGED",
            "ssh-host-key",
            "SSH Host Not Trusted",
            "The SSH server could not be verified. Its host key is unknown or has changed.",
            [
                "You have never connected to this host from this computer (connect once from a terminal and verify the fingerprint)",
                "The server key changed — this can indicate a man-in-the-middle attack",
            ],
            ["review-auth"]
        ),
        rule!(
            r"Permission denied \(publickey|sign_and_send_pubkey|no such identity|Load key .*: (invalid format|bad permissions)",
            "ssh-auth",
            "SSH Authentication Failed",
            "The SSH server rejected your key.",
            [
                "No SSH key is loaded in ssh-agent (keys with passphrases must be added with ssh-add)",
                "The public key is not registered with your account or deploy keys",
                "The key does not have write access to this repository",
            ],
            ["review-auth"]
        ),
        rule!(
            r"refusing to delete the current branch|deletion of the current branch prohibited",
            "default-branch-delete",
            "Cannot Delete the Default Branch",
            "The remote refused to delete this branch because it is the repository's default branch.",
            ["Change the default branch in the repository settings on GitHub first, if you really want to delete it"],
            []
        ),
        rule!(
            r"remote ref does not exist|unable to delete '.*': remote ref does not exist",
            "remote-branch-missing",
            "Remote Branch Not Found",
            "The branch does not exist on the remote (it may already have been deleted).",
            [],
            []
        ),
        rule!(
            r"GH006|protected branch hook declined|protected branch",
            "protected-branch",
            "Branch Is Protected",
            "The remote refused the change because the branch is protected.",
            ["Changes must go through a pull request", "Required status checks or reviews have not passed"],
            []
        ),
        rule!(
            r"GH013|push declined due to repository rule|push protection|secret scanning",
            "repository-rules",
            "Push Blocked by Repository Rules",
            "GitHub declined the push because it violates a repository rule.",
            ["A commit may contain a secret detected by push protection", "A ruleset restricts who can push to this branch"],
            []
        ),
        rule!(
            r"Permission to .+ denied|The requested URL returned error: 403|error: 403|HTTP 403|denied to ",
            "permission-denied",
            "Permission Denied",
            "The credentials were accepted, but they do not allow this operation on the repository.",
            [
                "The token does not have write access to this repository",
                "The GitHub App installation does not have \"Contents: Write\" permission",
                "The GitHub App is not installed on this repository",
                "The fine-grained token does not include this repository",
            ],
            ["review-auth"]
        ),
        rule!(
            r"Authentication failed|could not read Username|could not read Password|terminal prompts disabled|Invalid username or password|returned error: 401|HTTP Basic: Access denied|bad credentials",
            "auth-failed",
            "Authentication Failed",
            "The remote rejected the provided credentials.",
            [
                "Token expired or was revoked",
                "Token does not have repository access",
                "GitHub App installation does not have Contents: Write permission",
                "No credentials were supplied for a private repository",
            ],
            ["review-auth"]
        ),
        rule!(
            r"Repository not found|does not appear to be a git repository|repository '.*' not found",
            "repo-not-found",
            "Repository Not Found",
            "The remote repository does not exist, or the credentials cannot see it.",
            [
                "The remote URL is misspelled",
                "The repository is private and the credentials have no access to it",
                "The repository was renamed or deleted",
            ],
            ["review-auth", "open-settings"]
        ),
        rule!(
            r"Could not resolve host|Failed to connect|Connection timed out|Connection refused|Network is unreachable|unable to access .*: (Recv|Send) failure|SSL certificate problem|Operation timed out|connect to host .* port \d+|No route to host|Connection (closed|reset) by|kex_exchange_identification|banner exchange",
            "network",
            "Network Problem",
            "The remote server could not be reached.",
            [
                "You are offline or behind a proxy",
                "The server name is wrong",
                "A firewall blocks the connection",
                "A TLS certificate could not be verified",
            ],
            ["retry"]
        ),
        rule!(
            r"\[rejected\]|non-fast-forward|fetch first|Updates were rejected",
            "push-rejected",
            "Push Rejected — Remote Has New Commits",
            "The remote branch contains commits you do not have locally. Pull (with security review) first, then push again.",
            ["Someone else pushed to this branch", "You pushed from another computer"],
            ["pull"]
        ),
        rule!(
            r"CONFLICT|Automatic merge failed|could not apply|Resolve all conflicts manually",
            "conflict",
            "Merge Conflicts",
            "Git could not combine the changes automatically. Resolve the conflicted files to continue, or abort safely.",
            [],
            ["resolve-conflicts"]
        ),
        rule!(
            r"Your local changes to the following files would be overwritten|untracked working tree files would be overwritten|Please commit your changes or stash them|cannot (pull|rebase) with uncommitted changes|You have unstaged changes",
            "local-changes",
            "Local Changes Would Be Overwritten",
            "Git stopped to protect your uncommitted changes. Commit or stash them first.",
            [],
            []
        ),
        rule!(
            r"Not possible to fast-forward|Diverging branches|have diverged",
            "diverged",
            "Branches Have Diverged",
            "Your branch and the remote branch both have new commits. Choose \"Merge\" or \"Rebase\" to combine them.",
            [],
            []
        ),
        rule!(
            r"Please tell me who you are|empty ident name|unable to auto-detect email address",
            "identity-missing",
            "Git Identity Not Configured",
            "Git needs your name and email address to create commits.",
            [],
            ["set-identity"]
        ),
        rule!(
            r"gpg failed to sign|cannot run gpg|error: Couldn't load public key|ssh-keygen.*sign|failed to write commit object",
            "signing-failed",
            "Commit Signing Failed",
            "The commit could not be signed with the selected method.",
            [
                "GPG/SSH signing is not installed or configured",
                "The signing key is locked or missing",
                "user.signingkey points to a key that does not exist",
            ],
            []
        ),
        rule!(
            r"nothing to commit|no changes added to commit|nothing added to commit",
            "nothing-to-commit",
            "Nothing to Commit",
            "There are no staged changes. Stage files before committing.",
            [],
            []
        ),
        rule!(
            r"src refspec .* does not match any|does not have any commits yet|bad default revision 'HEAD'|ambiguous argument 'HEAD'",
            "no-commits",
            "No Commits Yet",
            "This branch has no commits. Create a commit first.",
            [],
            []
        ),
        rule!(
            r"has no upstream branch|no tracking information|no upstream configured",
            "no-upstream",
            "No Upstream Branch",
            "This branch is not connected to a remote branch yet. Push it first to create the remote branch.",
            [],
            []
        ),
        rule!(
            r"not fully merged",
            "branch-not-merged",
            "Branch Not Fully Merged",
            "This branch has commits that are not merged anywhere. Deleting it may lose work.",
            [],
            []
        ),
        rule!(
            r"index\.lock|Another git process seems to be running",
            "locked",
            "Repository Is Busy",
            "Another Git process is using this repository. Wait for it to finish and try again.",
            [
                "A terminal or editor is running Git",
                "A previous Git process crashed and left a lock file (.git/index.lock)",
            ],
            ["retry"]
        ),
        rule!(
            r"detected dubious ownership|safe\.directory",
            "dubious-ownership",
            "Repository Ownership Not Trusted",
            "Git refuses to work in this folder because it is owned by another user. Add it to safe.directory from a terminal only if you trust it.",
            [],
            []
        ),
        rule!(
            r"not a git repository",
            "not-a-repo",
            "Not a Git Repository",
            "The selected folder is not a Git repository.",
            [],
            []
        ),
        rule!(
            r"already exists and is not an empty directory|already exists",
            "already-exists",
            "Already Exists",
            "{op} failed because the target already exists.",
            [],
            []
        ),
        rule!(
            r"no rebase in progress|There is no merge to abort|no merge in progress",
            "no-operation",
            "Nothing to Continue or Abort",
            "No merge or rebase is currently in progress.",
            [],
            []
        ),
        rule!(
            r"Git is not installed or not on PATH",
            "git-missing",
            "Git Not Found",
            "Git is not installed or is not on your PATH. Install Git from https://git-scm.com and restart the app.",
            [],
            []
        ),
        rule!(
            r"timed out",
            "timeout",
            "Operation Timed Out",
            "The operation took too long and was stopped.",
            ["Slow or unstable network", "The repository is very large"],
            ["retry"]
        ),
    ]
});

pub fn friendly_from_git_output(operation: &str, text: &str, technical: &str) -> Value {
    static DENIED_TO: Lazy<Regex> =
        Lazy::new(|| js_regex(r"Permission to (\S+?)(?:\.git)? denied to ([A-Za-z0-9-]+)"));
    if let Some(m) = DENIED_TO.captures(text) {
        let (repo, login) = (&m[1], &m[2]);
        return json!({
            "code": "permission-denied",
            "title": format!("Signed In as {login}"),
            "message": format!("GitHub received {login}'s credentials, and {login} cannot write to {repo}. They usually come from Git Credential Manager, which remembers one login per host. Choose the account that owns the repository under \"Push as\" (its sign-in is used directly), or use a token of that account."),
            "reasons": [format!("Git Credential Manager still holds {login}'s login for github.com"), format!("{login} is not a collaborator on {repo}")],
            "actions": ["review-auth"],
            "technical": technical,
        });
    }
    for r in RULES.iter() {
        if r.test.is_match(text) {
            return json!({
                "code": r.code,
                "title": r.title,
                "message": r.message.replace("{op}", operation),
                "reasons": r.reasons,
                "actions": r.actions,
                "technical": technical,
            });
        }
    }
    json!({
        "code": "git-failed",
        "title": format!("{operation} Failed"),
        "message": "Git reported an error. See Technical Details for the exact output.",
        "reasons": [],
        "actions": ["retry"],
        "technical": technical,
    })
}

/// `toFriendlyError(err, operation)` for a failed git command (or an unexpected error).
pub fn friendly_from_git_error(operation: &str, e: &GitError) -> Value {
    if e.unexpected {
        return json!({
            "code": "unexpected",
            "title": format!("{operation} Failed"),
            "message": "Something unexpected went wrong.",
            "reasons": [],
            "actions": ["retry"],
            "technical": redact_secrets(&e.message, &[]),
        });
    }
    let exit = e.exit_code.map_or("n/a".to_string(), |c| c.to_string());
    let parts = [
        format!("$ {}", e.command),
        format!("exit code: {exit}"),
        crate::js::trim(&e.stderr).to_string(),
        crate::js::trim(&e.stdout).to_string(),
    ];
    let technical = redact_secrets(
        &parts
            .iter()
            .filter(|p| !p.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n"),
        &[],
    );
    friendly_from_git_output(
        operation,
        &format!("{}\n{}\n{}", e.message, e.stderr, e.stdout),
        &technical,
    )
}

/// `operationName(channel)` from src/main/ipc/register.ts.
pub fn operation_name(channel: &str) -> String {
    const NAMES: &[(&str, &str)] = &[
        ("push:execute", "Push"),
        ("push:prepare", "Push"),
        ("commit:execute", "Commit"),
        ("commit:prepare", "Commit"),
        ("pull:prepare", "Pull"),
        ("pull:execute", "Pull"),
        ("git:fetch", "Fetch"),
        ("repo:clone", "Clone"),
        ("repo:create", "Create repository"),
        ("pr:create", "Create pull request"),
        ("pr:prepare", "Pull request"),
        ("conflict:continue", "Continue"),
        ("conflict:abort", "Abort"),
    ];
    if let Some((_, n)) = NAMES.iter().find(|(c, _)| *c == channel) {
        return n.to_string();
    }
    let action = channel.split(':').nth(1).unwrap_or(channel);
    let mut out = String::new();
    for (i, c) in action.chars().enumerate() {
        if c.is_ascii_uppercase() {
            out.push(' ');
        }
        if i == 0 && !(c.is_ascii_uppercase()) {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_names() {
        assert_eq!(operation_name("graph:log"), "Log");
        assert_eq!(operation_name("git:stashList"), "Stash List");
        assert_eq!(operation_name("git:fetch"), "Fetch");
        assert_eq!(operation_name("graph:fileAt"), "File At");
    }

    #[test]
    fn rules_in_order() {
        let code = |t: &str| friendly_from_git_output("Log", t, "")["code"].clone();
        assert_eq!(code("fatal: bad revision 'x'"), "git-failed");
        assert_eq!(
            code("fatal: Unable to create '/r/.git/index.lock': File exists"),
            "locked"
        );
        assert_eq!(code("CONFLICT (content): x"), "conflict");
        assert_eq!(
            code("remote: Permission to o/r.git denied to bob."),
            "permission-denied"
        );
        assert_eq!(code("fatal: not a git repository"), "not-a-repo");
        // ssh without a connection says nothing about the key; a refused key is something else.
        let end = "\nfatal: Could not read from remote repository.";
        for said in [
            "ssh: Could not resolve hostname gitlab.com: Name or service not known",
            "ssh: connect to host gitlab.com port 22: No route to host",
            "Connection closed by 172.65.251.78 port 22",
            "Connection reset by 172.65.251.78 port 22",
            "kex_exchange_identification: read: Connection reset by peer",
            "banner exchange: Connection to 172.65.251.78 port 22: Software caused connection abort",
        ] {
            assert_eq!(code(&format!("{said}{end}")), "network", "{said}");
        }
        let refused = code(&format!(
            "git@gitlab.com: Permission denied (publickey).{end}"
        ));
        assert_ne!(refused, "network");
    }
}
