//! `parsePushRejection` (src/main/git/pushRules.ts): GitHub's push rejection output (GH013
//! rulesets / push protection, GH006 branch protection, GH001 large files) as structured
//! violations. Pure: it only reads the text git printed.

use crate::js::{self, regex as re};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};

const ADMIN: &str = "A repository administrator (Settings → Rules → Rulesets, or Settings → Branches) — or an organisation owner for organisation rulesets.";

struct Entry {
    title: &'static str,
    explanation: &'static str,
    needed: &'static str,
    fixes: &'static [&'static str],
    locally_fixable: bool,
    who: Option<&'static str>,
}

fn catalog(id: &str) -> Entry {
    let e = |title, explanation, needed, fixes, locally_fixable, who| Entry {
        title,
        explanation,
        needed,
        fixes,
        locally_fixable,
        who,
    };
    match id {
        "secret" => e(
            "A secret was found in your commits (push protection)",
            "GitHub scanned the commits you are pushing and found something that looks like a password, token or key. Pushing it would expose it to everyone who can read the repository.",
            "Remove the secret from every unpushed commit that contains it (editing the file in a new commit is not enough — it stays in history). Then rotate the secret if it was real.",
            &["drop-file", "unblock-secret"],
            true,
            Some("If it is a false positive or a test value, someone allowed to bypass push protection can allow it through the link GitHub provided."),
        ),
        "file-size" => e(
            "A file is too large",
            "The push contains a file larger than the limit allowed by GitHub or by a repository rule.",
            "Remove the large file from the unpushed commits (store it with Git LFS or outside the repository instead).",
            &["drop-file"],
            true,
            None,
        ),
        "file-path" => e(
            "A restricted file path was changed",
            "A repository rule forbids pushing changes to certain paths (for example workflow files, secrets folders or generated files).",
            "Remove the changes to the restricted path(s) from the unpushed commits, or ask an administrator to change the rule.",
            &["drop-file", "admin"],
            true,
            Some(ADMIN),
        ),
        "file-extension" => e(
            "A restricted file type was added",
            "A repository rule forbids files with certain extensions (for example executables or archives).",
            "Remove those files from the unpushed commits.",
            &["drop-file", "admin"],
            true,
            Some(ADMIN),
        ),
        "path-length" => e(
            "A file path is too long",
            "A repository rule limits how long file paths may be.",
            "Rename or move the file to a shorter path, or remove it from the unpushed commits.",
            &["drop-file"],
            true,
            None,
        ),
        "pull-request" => e(
            "Changes must go through a pull request",
            "This branch does not accept direct pushes. Every change has to be proposed in a pull request and merged there.",
            "Push your commits to a new branch and open a pull request into this branch.",
            &["push-to-branch", "admin"],
            false,
            Some(ADMIN),
        ),
        "status-checks" => e(
            "Required status checks must pass first",
            "This branch only accepts commits whose required checks (CI) have passed — which can only happen on a pull request or another branch.",
            "Push to a new branch, let the checks run, and merge through a pull request.",
            &["push-to-branch", "admin"],
            false,
            Some(ADMIN),
        ),
        "reviews" => e(
            "An approving review is required",
            "This branch requires approval from reviewers before changes land.",
            "Open a pull request from a new branch and get the required approvals.",
            &["push-to-branch", "admin"],
            false,
            Some(ADMIN),
        ),
        "signatures" => e(
            "Commits must have verified signatures",
            "Every commit pushed to this branch must be signed (GPG, SSH or S/MIME) with a key GitHub can verify.",
            "Recreate the listed unpushed commits signed (Commit → GPG) with a key added to your GitHub account, or push to another branch.",
            &["sign-commits", "push-to-branch"],
            false,
            Some("Add your signing key in GitHub → Settings → SSH and GPG keys. An administrator can relax the rule."),
        ),
        "linear-history" => e(
            "Merge commits are not allowed (linear history)",
            "This branch requires a straight line of commits. Your push contains merge commits.",
            "Rebase your commits onto the remote branch instead of merging, or merge through a pull request with squash/rebase.",
            &["rebase", "push-to-branch"],
            false,
            Some(ADMIN),
        ),
        "non-fast-forward" => e(
            "Force pushes / history rewrites are blocked",
            "The remote branch has commits you do not have, and this branch forbids overwriting history.",
            "Pull (Review) the latest changes first, then push again.",
            &["pull-first"],
            false,
            None,
        ),
        "restricted-ref" => e(
            "You may not update this branch",
            "Only specific people, teams or apps may create, update or delete this branch.",
            "Push to a different branch and open a pull request, or ask to be added to the allowed list.",
            &["push-to-branch", "admin"],
            false,
            Some(ADMIN),
        ),
        "commit-message" => e(
            "A commit message does not match the required pattern",
            "A rule requires commit messages in a specific format (for example a ticket number or conventional prefix).",
            "Recreate the listed commits with compliant messages (or ask an administrator about the pattern).",
            &["reword", "admin"],
            false,
            Some(ADMIN),
        ),
        "email-pattern" => e(
            "An author / committer email is not allowed",
            "A rule only accepts commits from specific email addresses or domains.",
            "Set your Git identity to an allowed email (Settings tab) and recreate the listed commits.",
            &["reword", "admin"],
            false,
            Some(ADMIN),
        ),
        "ref-name" => e(
            "The branch name is not allowed",
            "A rule only accepts branch names matching a pattern.",
            "Push to a branch whose name follows the required pattern.",
            &["push-to-branch", "admin"],
            false,
            Some(ADMIN),
        ),
        "code-scanning" => e(
            "Code scanning results block this push",
            "A rule requires code scanning to pass for this branch.",
            "Push to a new branch, fix the reported alerts and merge through a pull request.",
            &["push-to-branch"],
            false,
            Some(ADMIN),
        ),
        "deployments" => e(
            "A successful deployment is required",
            "A rule requires changes to be deployed to an environment before they reach this branch.",
            "Merge through a pull request after the deployment succeeds.",
            &["push-to-branch"],
            false,
            Some(ADMIN),
        ),
        "workflows" => e(
            "Required workflows must pass",
            "A rule requires specific GitHub Actions workflows to succeed for this branch.",
            "Push to a new branch and merge through a pull request once the workflows pass.",
            &["push-to-branch"],
            false,
            Some(ADMIN),
        ),
        _ => e(
            "A repository rule blocked the push",
            "GitHub rejected the push because of a rule Git Baba does not recognise. GitHub’s exact message is shown below.",
            "Read GitHub’s message; usually pushing to a new branch and opening a pull request works.",
            &["push-to-branch", "admin"],
            false,
            Some(ADMIN),
        ),
    }
}

static CLASSIFY: Lazy<Vec<(Regex, &'static str)>> = Lazy::new(|| {
    [
        (r"secret", "secret"),
        (r"pull request", "pull-request"),
        (r"status check", "status-checks"),
        (r"approving review|review(s)? (is|are) required|code owner", "reviews"),
        (r"verified signature|must be signed", "signatures"),
        (r"merge commit|linear history", "linear-history"),
        (r"force.?push|non-fast-forward|cannot rewrite history", "non-fast-forward"),
        (r"path length|path.*too long", "path-length"),
        (r"file extension", "file-extension"),
        (r"file size|too large|exceeds.*limit", "file-size"),
        (r"file path|restricted (file|path)|path is restricted", "file-path"),
        (r"commit message", "commit-message"),
        (r"(author|committer).*e-?mail", "email-pattern"),
        (r"(branch|tag|ref) name", "ref-name"),
        (r"code scanning|code quality", "code-scanning"),
        (r"deployment", "deployments"),
        (r"workflow", "workflows"),
        (
            r"cannot (update|create|delete)|restrict(ed)? (creations?|updates?|deletions?)|protected ref|not allowed to (push|update)",
            "restricted-ref",
        ),
    ]
    .into_iter()
    .map(|(p, id)| (re(p, "i"), id))
    .collect()
});

pub fn classify_rule(text: &str) -> &'static str {
    CLASSIFY
        .iter()
        .find(|(r, _)| r.is_match(text))
        .map_or("unknown", |(_, id)| id)
}

/// A JS number as JSON: whole numbers as integers, NaN as null.
fn num(v: f64) -> Value {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 9e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

fn clean_lines(raw: &str) -> Vec<String> {
    static REMOTE: Lazy<Regex> = Lazy::new(|| re(r"^remote:\s?", ""));
    static TRAIL: Lazy<Regex> = Lazy::new(|| re(r"\s+$", ""));
    static ERROR: Lazy<Regex> = Lazy::new(|| re(r"^error:\s*", ""));
    static NL: Lazy<Regex> = Lazy::new(|| Regex::new(r"\r?\n").unwrap());
    NL.split(raw)
        .map(|l| {
            let l = REMOTE.replace(l, "");
            let l = TRAIL.replace(&l, "");
            ERROR.replace(&l, "").into_owned()
        })
        .collect()
}

fn violation(id: &str, message: &str, extra: Value) -> Value {
    let c = catalog(id);
    let mut v = json!({
        "id": id,
        "title": c.title,
        "githubMessage": message,
        "explanation": c.explanation,
        "needed": c.needed,
        "fixes": c.fixes,
        "locallyFixable": c.locally_fixable,
        "whoCanFix": c.who,
        "files": [],
        "commits": [],
        "checks": [],
        "unblockUrl": null,
        "status": "unchecked",
    });
    for (k, x) in extra.as_object().into_iter().flatten() {
        v[k] = x.clone();
    }
    v
}

static SHA: Lazy<Regex> = Lazy::new(|| re(r"\b[0-9a-f]{40}\b", ""));

fn unique_shas(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in SHA.find_iter(text) {
        if !out.iter().any(|x| x == m.as_str()) {
            out.push(m.as_str().to_string());
        }
    }
    out
}

fn quoted(text: &str) -> Vec<String> {
    static Q: Lazy<Regex> = Lazy::new(|| re(r#""([^"]+)""#, ""));
    Q.captures_iter(text).map(|c| c[1].to_string()).collect()
}

/// File references in detail lines: "path: a/b.txt:12", "<sha>: a/b.txt".
fn files_from(lines: &[String]) -> Value {
    static COMMIT: Lazy<Regex> = Lazy::new(|| re(r"commit:\s*([0-9a-f]{40})", ""));
    static PATH: Lazy<Regex> = Lazy::new(|| re(r"path:\s*(\S+?)(?::(\d+))?$", ""));
    static SHA_PATH: Lazy<Regex> = Lazy::new(|| re(r"^([0-9a-f]{40}):\s*(\S.*)$", ""));
    let mut files: Vec<(String, Option<String>, Option<f64>)> = Vec::new();
    let mut commit: Option<String> = None;
    for l in lines {
        if let Some(c) = COMMIT.captures(l) {
            commit = Some(c[1].to_string());
        }
        let t = js::trim(l);
        if let Some(p) = PATH.captures(t) {
            files.push((
                p[1].to_string(),
                commit.clone(),
                p.get(2).map(|n| js::number(n.as_str())),
            ));
            continue;
        }
        if let Some(s) = SHA_PATH.captures(t) {
            files.push((js::trim(&s[2]).to_string(), Some(s[1].to_string()), None));
        }
    }
    let mut seen = std::collections::HashSet::new();
    let key = |f: &(String, Option<String>, Option<f64>)| {
        let line = f.2.map_or("null".to_string(), |n| num(n).to_string());
        format!("{}|{}|{}", f.0, f.1.as_deref().unwrap_or("null"), line)
    };
    Value::Array(
        files
            .into_iter()
            .filter(|f| seen.insert(key(f)))
            .map(|(path, commit, line)| json!({ "path": path, "commit": commit, "line": line.map(num), "sizeMb": null }))
            .collect(),
    )
}

pub fn parse_push_rejection(text: &str) -> Option<Value> {
    let is_rules = re(
        r"GH013|repository rule violations|push declined due to repository rule",
        "i",
    )
    .is_match(text);
    let is_protected = re(
        r"GH006|protected branch hook declined|protected branch update failed",
        "i",
    )
    .is_match(text);
    let is_large = re(r"GH001|exceeds GitHub's file size limit", "i").is_match(text);
    let is_secret = re(r"push protection|push cannot contain secrets", "i").is_match(text);
    if !is_rules && !is_protected && !is_large && !is_secret {
        return None;
    }
    let lines = clean_lines(text);
    let push_protection = re(r"push protection", "i");
    let reference = re(r"for (refs\/heads\/[^\s.]+(?:\.[^\s.]+)*)", "")
        .captures(text)
        .map(|c| c[1].to_string());
    let rules_url = re(r"(https?:\/\/\S+\/rules\S*)", "")
        .captures(text)
        .map(|c| c[1].to_string());
    let mut violations: Vec<Value> = Vec::new();

    // GH001: large files
    let large: Vec<regex::Captures> = re(
        r"File (.+?) is ([\d.]+) MB; this exceeds GitHub's file size limit of ([\d.]+) MB",
        "",
    )
    .captures_iter(text)
    .collect();
    if let Some(first) = large.first() {
        let message = large
            .iter()
            .map(|m| m[0].to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let files: Vec<Value> = large
            .iter()
            .map(|m| json!({ "path": js::trim(&m[1]), "commit": null, "line": null, "sizeMb": num(js::number(&m[2])) }))
            .collect();
        violations.push(violation(
            "file-size",
            &message,
            json!({ "files": files, "title": format!("File larger than GitHub's {} MB limit", &first[3]) }),
        ));
    }

    // Push protection (secrets)
    if is_secret {
        let start = lines.iter().position(|l| push_protection.is_match(l));
        let block: &[String] = match start {
            Some(s) => &lines[s..],
            None => &lines,
        };
        let joined = block.join("\n");
        let resolve = re(r"resolve the following", "i");
        let mut types: Vec<String> = Vec::new();
        for c in re(r"—{1,}\s*([^—\n]+?)\s*—{2,}", "").captures_iter(&joined) {
            let t = js::trim(&c[1]).to_string();
            if !resolve.is_match(&t) && !types.contains(&t) {
                types.push(t);
            }
        }
        let unblock = re(
            r"(https?:\/\/\S+\/secret-scanning\/unblock-secret\/\S+)",
            "",
        )
        .captures(text)
        .map(|c| c[1].to_string());
        let cannot = re(r"push cannot contain secrets", "i");
        let first = block
            .iter()
            .find(|l| cannot.is_match(l))
            .map_or("Push cannot contain secrets", |s| s.as_str());
        let message = js::trim(&re(r"^\s*-\s*", "").replace(first, "")).to_string();
        let title = if types.is_empty() {
            catalog("secret").title.to_string()
        } else {
            format!("Secret detected: {}", types.join(", "))
        };
        violations.push(violation(
            "secret",
            &message,
            json!({ "files": files_from(block), "commits": unique_shas(&joined), "unblockUrl": unblock, "title": title }),
        ));
    }

    // Ruleset bullets ("- Changes must be made through a pull request.")
    if is_rules {
        let secret_start = lines.iter().position(|l| push_protection.is_match(l));
        let rule_lines = &lines[..secret_start.unwrap_or(lines.len())];
        let bullet = re(r"^\s{0,2}-\s+(.+)$", "");
        let sha_bullet = re(r"^\s*-\s*[0-9a-f]{40}", "");
        let detail_meta = re(r"^\s*(path:|commit:)", "");
        let spaces = re(r"\s+", "");
        let mut current: Option<(String, Vec<String>)> = None;
        let flush = |current: &mut Option<(String, Vec<String>)>, violations: &mut Vec<Value>| {
            let Some((head, detail)) = current.take() else {
                return;
            };
            let id = classify_rule(&head);
            if id == "secret" && violations.iter().any(|v| v["id"] == "secret") {
                return;
            }
            let mut parts = vec![head.clone()];
            parts.extend(
                detail
                    .iter()
                    .filter(|d| {
                        !js::trim(d).is_empty() && !SHA.is_match(d) && !detail_meta.is_match(d)
                    })
                    .cloned(),
            );
            let message = js::trim(&spaces.replace_all(&parts.join(" "), " ")).to_string();
            violations.push(violation(
                id,
                &message,
                json!({ "files": files_from(&detail), "commits": unique_shas(&detail.join("\n")), "checks": quoted(&head) }),
            ));
        };
        for l in rule_lines {
            match bullet.captures(l) {
                Some(b) if !sha_bullet.is_match(l) => {
                    flush(&mut current, &mut violations);
                    current = Some((js::trim(&b[1]).to_string(), Vec::new()));
                }
                _ => {
                    if let Some((_, detail)) = current.as_mut() {
                        detail.push(l.clone());
                    }
                }
            }
        }
        flush(&mut current, &mut violations);
    }

    // GH006: classic branch protection
    if is_protected {
        let noise = re(r"GH006|protected branch|^To |^!|^Done$|^\s*$", "i");
        let url = re(r"^https?:", "");
        let mut found: Vec<String> = violations
            .iter()
            .filter_map(|v| v["id"].as_str().map(str::to_string))
            .collect();
        for m in lines.iter().filter(|l| {
            !js::trim(l).is_empty()
                && !noise.is_match(l)
                && !url.is_match(js::trim(l))
                && l.encode_utf16().count() < 300
        }) {
            let id = classify_rule(m);
            if id == "unknown" || found.iter().any(|f| f == id) {
                continue;
            }
            found.push(id.to_string());
            violations.push(violation(id, js::trim(m), json!({ "checks": quoted(m) })));
        }
        if violations.is_empty() {
            violations.push(violation(
                "restricted-ref",
                "Protected branch update failed",
                json!({}),
            ));
        }
    }

    let non_empty: Vec<&String> = lines.iter().filter(|l| !js::trim(l).is_empty()).collect();
    if violations.is_empty() {
        let head: Vec<&str> = non_empty.iter().take(6).map(|s| s.as_str()).collect();
        violations.push(violation("unknown", &head.join(" "), json!({})));
    }
    let kind = if is_secret && !is_rules {
        "push-protection"
    } else if is_large && !is_rules {
        "file-size"
    } else if is_protected && !is_rules {
        "branch-protection"
    } else {
        "ruleset"
    };
    Some(json!({
        "kind": kind,
        "ref": reference,
        "rulesUrl": rules_url,
        "violations": violations,
        "raw": non_empty.iter().take(80).collect::<Vec<_>>(),
        "commits": [],
        "branch": "",
        "remote": "",
        "remoteBranch": "",
        "canRewrite": false,
    }))
}

/// Recorded calls of the original module (cases/units/pushRules.jsonl), replayed by the gate.
pub const FUNCTIONS: &[&str] = &["parsePushRejection"];

pub fn replay(name: &str, args: &[Value]) -> Result<Option<Value>, String> {
    let text = args.first().and_then(Value::as_str);
    match name {
        // `raw ?? ''`
        "parsePushRejection" => Ok(Some(
            parse_push_rejection(text.unwrap_or("")).unwrap_or(Value::Null),
        )),
        "classifyRule" => Ok(Some(json!(classify_rule(
            text.ok_or("classifyRule: text")?
        )))),
        _ => Err(format!("{name}: not ported")),
    }
}
