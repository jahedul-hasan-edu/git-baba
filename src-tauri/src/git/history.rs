//! History reads from src/main/git/GitService.ts: graph log (with branch / merged / release
//! labels), commit details, compare, a file at a commit, and blame.

use super::parsers::{
    self, branch_from_merge_subject, merge_numstat, parse_graph_log, parse_name_rev,
    parse_unified_diff, CommitStatFile, FileDiff, GraphCommit, GRAPH_FIELDS, GRAPH_FORMAT,
};
use super::runner::{GitError, RunOpts};
use super::service::{iso_millis, GitService};
use crate::js;
use crate::ported::common::Friendly;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};

pub const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const SAFE_DIFF: [&str; 3] = ["--no-ext-diff", "--no-textconv", "--no-color"];
const MB: usize = 1024 * 1024;

/// A git failure (the caller hands it to the original, which explains it) or an app error.
#[derive(Debug)]
pub enum HistoryError {
    Git(GitError),
    App(Friendly),
}

impl From<GitError> for HistoryError {
    fn from(e: GitError) -> Self {
        HistoryError::Git(e)
    }
}

impl From<Friendly> for HistoryError {
    fn from(e: Friendly) -> Self {
        HistoryError::App(e)
    }
}

pub(crate) type R<T> = Result<T, HistoryError>;

pub(crate) fn app(
    code: &'static str,
    title: &'static str,
    message: impl Into<String>,
) -> HistoryError {
    HistoryError::App(Friendly {
        code,
        title: title.into(),
        message: message.into(),
        ..Default::default()
    })
}

pub static OID_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^[0-9a-f]{40}([0-9a-f]{24})?$").unwrap());

pub(crate) fn assert_oid(oid: &str) -> R<()> {
    if OID_RE.is_match(oid) {
        Ok(())
    } else {
        Err(app(
            "invalid-revision",
            "Invalid Commit",
            "An invalid commit id was supplied.",
        ))
    }
}

/// Accepts commit ids and ref names; refuses anything that could be read as an option.
pub fn assert_revision(rev: &str) -> R<()> {
    static BAD: Lazy<Regex> =
        Lazy::new(|| Regex::new(&format!(r"[{}\x00~^:?*\[\\]", js::JS_SPACE_CLASS)).unwrap());
    let stem = rev.strip_suffix("^{commit}").unwrap_or(rev);
    if rev.is_empty()
        || rev.starts_with('-')
        || rev.encode_utf16().count() > 300
        || BAD.is_match(stem)
    {
        return Err(app(
            "invalid-revision",
            "Invalid Revision",
            format!("\"{rev}\" is not a valid revision."),
        ));
    }
    Ok(())
}

/// `sanitizeRepoPaths(root, [p])` (src/main/util/paths.ts): a repository-relative path that stays
/// inside the working tree and outside .git, in git's forward-slash form.
/// `resolveInsideRepo`: the path's normalized segments (`path.relative(root, full)`).
pub fn resolve_inside_repo(rel: &str) -> R<Vec<String>> {
    let invalid = |m: &str| HistoryError::App(Friendly::invalid(m));
    let len = rel.encode_utf16().count();
    if len == 0 || len > 4096 || rel.contains('\0') {
        return Err(invalid("Invalid file path"));
    }
    let drive =
        rel.len() >= 2 && rel.as_bytes()[0].is_ascii_alphabetic() && rel.as_bytes()[1] == b':';
    let seps: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    if rel.starts_with(seps) || drive {
        return Err(invalid("File paths must be relative to the repository"));
    }
    // path.normalize: "." and empty segments go, ".." removes the segment before it.
    let mut parts: Vec<&str> = Vec::new();
    for seg in rel.split(seps) {
        match seg {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| *p != "..") => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    if parts.contains(&"..") {
        return Err(invalid("File path escapes the repository"));
    }
    if parts.iter().any(|s| s.to_lowercase() == ".git") {
        return Err(invalid("The .git directory cannot be modified directly"));
    }
    if parts.is_empty() {
        return Err(invalid("File path escapes the repository"));
    }
    Ok(parts.into_iter().map(str::to_string).collect())
}

/// `sanitizeRepoPaths(root, [p])[0]`: checked, in git's forward-slash form.
pub fn sanitize_repo_path(rel: &str) -> R<String> {
    resolve_inside_repo(rel)?;
    Ok(rel.replace('\\', "/"))
}

/// `Date.parse` for the ISO-8601 dates git prints (%aI, %cI); milliseconds since 1970.
pub(crate) fn parse_iso_ms(s: &str) -> Option<f64> {
    static ISO: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.(\d+))?(Z|([+-])(\d{2}):(\d{2}))$")
            .unwrap()
    });
    let m = ISO.captures(s)?;
    let n = |i: usize| m[i].parse::<i64>().unwrap_or(0);
    let (y, mo, d) = (n(1), n(2), n(3));
    // Days from civil (Howard Hinnant).
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = if mo > 2 { mo - 3 } else { mo + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let mut secs = days * 86_400 + n(4) * 3600 + n(5) * 60 + n(6);
    if m.get(9).is_some() {
        let off = n(10) * 3600 + n(11) * 60;
        secs -= if &m[9] == "+" { off } else { -off };
    }
    let frac = m
        .get(7)
        .map(|f| format!("0.{}", f.as_str()).parse::<f64>().unwrap_or(0.0))
        .unwrap_or(0.0);
    Some(secs as f64 * 1000.0 + (frac * 1000.0).floor())
}

// ------------------------------------------------------------------ types

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Released {
    pub tag: String,
    pub exact: bool,
}

/// A commit with the labels graphLogDecorated adds. `None` = not set (left out of the JSON);
/// `Some(None)` = set to null.
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LabeledCommit {
    #[serde(flatten)]
    pub commit: GraphCommit,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub released_in: Option<Option<Released>>,
}

impl LabeledCommit {
    fn new(commit: GraphCommit) -> Self {
        LabeledCommit {
            commit,
            branch: None,
            merged: None,
            released_in: None,
        }
    }
    fn hash(&self) -> &str {
        self.commit.hash.as_deref().unwrap_or("")
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GraphPage {
    pub commits: Vec<LabeledCommit>,
    pub has_more: bool,
    pub main_ref: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GraphLabel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub released_in: Option<Option<Released>>,
}

#[derive(Debug, Clone, Default)]
pub struct HistoryQuery {
    /// current | all | remotes | tags | ref
    pub scope: String,
    pub r#ref: Option<String>,
    pub author: Option<String>,
    pub since_days: Option<i64>,
    pub search: Option<String>,
    pub skip: i64,
    pub limit: i64,
    pub decorate: bool,
    /// only | exclude
    pub worktrees: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetails {
    #[serde(flatten)]
    pub commit: GraphCommit,
    pub body: String,
    pub committer: String,
    pub committer_date: String,
    pub files: Vec<CommitStatFile>,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub additions: f64,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub deletions: f64,
    pub diffs: Vec<FileDiff>,
    pub is_merge: bool,
}

#[derive(Serialize, Debug)]
pub struct CompareResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<GraphCommit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<GraphCommit>,
    pub files: Vec<CommitStatFile>,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub additions: f64,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub deletions: f64,
    pub diffs: Vec<FileDiff>,
}

#[derive(Serialize, Debug)]
pub struct FileAtCommit {
    pub path: String,
    pub hash: String,
    pub content: String,
    pub binary: bool,
    pub truncated: bool,
}

#[derive(Serialize, Debug)]
pub struct BlameInfo {
    pub lines: Vec<String>,
    pub commits: Map<String, Value>,
}

fn sums(files: &[CommitStatFile]) -> (f64, f64) {
    files
        .iter()
        .fold((0.0, 0.0), |(a, d), f| (a + f.additions, d + f.deletions))
}

/// `git worktree list --porcelain` → the branch each worktree has checked out.
fn worktree_branches(out: &str) -> Vec<String> {
    let mut list: Vec<Option<String>> = Vec::new();
    for raw in out.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let line = js::trim_end(line);
        if line.starts_with("worktree ") {
            list.push(None);
        } else if let (Some(cur), Some(b)) = (list.last_mut(), line.strip_prefix("branch ")) {
            *cur = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_string());
        }
    }
    list.into_iter()
        .flatten()
        .filter(|b| !b.is_empty())
        .collect()
}

/// `--glob` wildcards escaped.
fn glob_escape(b: &str) -> String {
    let mut s = String::with_capacity(b.len());
    for c in b.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']') {
            s.push('\\');
        }
        s.push(c);
    }
    s
}

/// Repositories whose commit-graph file was already written (or found) by this process.
static GRAPH_WRITES: Lazy<Mutex<HashSet<std::path::PathBuf>>> =
    Lazy::new(|| Mutex::new(HashSet::new()));

impl GitService {
    /// `tryRevParse`: the commit `rev` names, or None (never fails).
    pub async fn try_rev_parse(&self, rev: &str) -> Option<String> {
        assert_revision(rev).ok()?;
        let arg = format!("{rev}^{{commit}}");
        let out = self
            .out(&["rev-parse", "--verify", "--quiet", "--end-of-options", &arg])
            .await
            .ok()?;
        let t = js::trim(&out);
        (!t.is_empty()).then(|| t.to_string())
    }

    /// The main branch: what origin/HEAD points to, else origin/main, origin/master, main, master.
    pub async fn main_ref(&self) -> Option<String> {
        let opts = RunOpts {
            ok_exit_codes: vec![1, 128],
            ..Default::default()
        };
        let via_head = match self
            .git_full(
                &[
                    "symbolic-ref",
                    "--quiet",
                    "--short",
                    "refs/remotes/origin/HEAD",
                ],
                opts,
            )
            .await
        {
            Ok((out, 0)) => js::trim(&out).to_string(),
            _ => String::new(),
        };
        for c in [
            via_head.as_str(),
            "origin/main",
            "origin/master",
            "main",
            "master",
        ] {
            if c.is_empty() {
                continue;
            }
            if self
                .try_rev_parse(&format!("{c}^{{commit}}"))
                .await
                .is_some()
            {
                return Some(c.to_string());
            }
        }
        None
    }

    /// Writes Git's commit-graph file once in the background when there is none (makes
    /// `--topo-order` incremental on large repositories). Never waited for.
    fn ensure_commit_graph(&self) {
        let svc = GitService::new(self.root().to_path_buf(), false);
        tokio::spawn(async move {
            let Ok(out) = svc.out(&["rev-parse", "--git-common-dir"]).await else {
                return;
            };
            let common = svc.root().join(js::trim(&out));
            let common = std::fs::canonicalize(&common).unwrap_or(common);
            if !GRAPH_WRITES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(common.clone())
            {
                return;
            }
            let info = common.join("objects").join("info");
            if info.join("commit-graph").exists()
                || info
                    .join("commit-graphs")
                    .join("commit-graph-chain")
                    .exists()
            {
                return;
            }
            let opts = RunOpts {
                timeout: Some(Duration::from_secs(30 * 60)),
                ..Default::default()
            };
            let _ = svc
                .git(
                    &["commit-graph", "write", "--reachable", "--changed-paths"],
                    opts,
                )
                .await;
        });
    }

    pub async fn graph_log(&self, q: &HistoryQuery) -> R<(Vec<GraphCommit>, bool)> {
        if !self.has_head().await {
            return Ok((vec![], false));
        }
        let limit = q.limit.clamp(1, 2000);
        let mut args: Vec<String> = vec![
            "log".into(),
            "--topo-order".into(),
            "--decorate=short".into(),
            format!("--format={GRAPH_FORMAT}"),
            format!("--max-count={}", limit + 1),
            format!("--skip={}", q.skip),
        ];
        match q.scope.as_str() {
            "all" => match q.worktrees.as_deref() {
                None => {
                    args.extend(["--branches", "--remotes", "--tags", "HEAD"].map(String::from))
                }
                Some(mode) => {
                    let held =
                        worktree_branches(&self.out(&["worktree", "list", "--porcelain"]).await?);
                    if mode == "only" {
                        if held.is_empty() {
                            args.push("HEAD".into());
                        }
                        for b in &held {
                            args.push(format!("--glob=refs/remotes/*/{}", glob_escape(b)));
                            args.push(format!("refs/heads/{b}"));
                        }
                    } else {
                        for b in &held {
                            args.push(format!("--exclude=refs/heads/{}", glob_escape(b)));
                            args.push(format!("--exclude=refs/remotes/*/{}", glob_escape(b)));
                        }
                        args.extend(
                            ["--exclude=refs/remotes/*/HEAD", "--branches", "--remotes"]
                                .map(String::from),
                        );
                    }
                }
            },
            "remotes" => args.push("--remotes".into()),
            "tags" => args.push("--tags".into()),
            "ref" => {
                let Some(r) = q.r#ref.as_deref().filter(|r| !r.is_empty()) else {
                    return Err(app(
                        "invalid-revision",
                        "Select a Branch",
                        "Choose a branch or tag to show.",
                    ));
                };
                assert_revision(r)?;
                args.push("--end-of-options".into());
                args.push(r.to_string());
            }
            _ => args.push("HEAD".into()),
        }
        // Author and message filters are literal (fixed-string) matches, never regular expressions.
        let mut filters: Vec<String> = Vec::new();
        if let Some(a) = q.author.as_deref().filter(|a| !a.is_empty()) {
            filters.push(format!("--author={a}"));
        }
        if let Some(d) = q.since_days.filter(|d| *d != 0) {
            filters.push(format!("--since={d}.days.ago"));
        }
        let search = q.search.as_deref().map(js::trim).unwrap_or("");
        let big = || RunOpts {
            max_buffer: Some(64 * MB),
            ..Default::default()
        };
        static HASHY: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[0-9a-f]{4,40}$").unwrap());
        if !search.is_empty() && HASHY.is_match(search) {
            // Looks like a commit id: try a hash-prefix match first.
            let mut a: Vec<&str> = vec![&args[0]];
            a.extend(filters.iter().map(String::as_str));
            a.push("--fixed-strings");
            a.extend(args[1..].iter().map(String::as_str));
            a.push("--");
            let all = parse_graph_log(&self.git(&a, big()).await?);
            let lower = search.to_lowercase();
            let hits: Vec<GraphCommit> = all
                .into_iter()
                .filter(|c| c.hash.as_deref().is_some_and(|h| h.starts_with(&lower)))
                .collect();
            if !hits.is_empty() {
                return Ok((hits, false));
            }
        }
        if !search.is_empty() {
            filters.push("-i".into());
            filters.push(format!("--grep={search}"));
        }
        if !filters.is_empty() {
            filters.push("--fixed-strings".into());
        }
        args.splice(1..1, filters);
        args.push("--".into());
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut commits = parse_graph_log(&self.git(&a, big()).await?);
        let more = commits.len() > limit as usize;
        commits.truncate(limit as usize);
        Ok((commits, more))
    }

    /// graphLog plus, for every commit, the branch it was made on and whether main contains it.
    pub async fn graph_log_decorated(&self, q: &HistoryQuery) -> R<GraphPage> {
        self.ensure_commit_graph();
        let (res, main) = tokio::join!(self.graph_log(q), self.main_ref());
        let (commits, has_more) = res?;
        let mut commits: Vec<LabeledCommit> = commits.into_iter().map(LabeledCommit::new).collect();
        if q.decorate && !commits.is_empty() {
            self.label(&mut commits, main.as_deref()).await;
        }
        Ok(GraphPage {
            commits,
            has_more,
            main_ref: main,
        })
    }

    /// Labels are a convenience: a failure in one never hides the history itself.
    async fn label(&self, commits: &mut [LabeledCommit], main: Option<&str>) {
        let hashes: Vec<String> = commits.iter().map(|c| c.hash().to_string()).collect();
        let dates: Vec<Option<String>> = commits.iter().map(|c| c.commit.date.clone()).collect();
        let (branches, merged, tags) = tokio::join!(
            self.branch_labels(&hashes),
            self.merged_labels(&hashes, &dates, main),
            self.tag_labels(&hashes),
        );
        if let Ok(b) = branches {
            for (c, b) in commits.iter_mut().zip(b) {
                c.branch = Some(b);
            }
        }
        if let Some(m) = merged {
            for (c, m) in commits.iter_mut().zip(m) {
                c.merged = Some(m);
            }
        }
        // Tags are set chunk by chunk, as far as they got.
        for (c, t) in commits.iter_mut().zip(tags) {
            c.released_in = Some(t);
        }
    }

    async fn merged_labels(
        &self,
        hashes: &[String],
        dates: &[Option<String>],
        main: Option<&str>,
    ) -> Option<Vec<bool>> {
        let oid = self.try_rev_parse(&format!("{}^{{commit}}", main?)).await?;
        // Only walk main back to (a day before) the oldest commit asked about.
        let oldest = dates
            .iter()
            .filter_map(|d| d.as_deref().and_then(parse_iso_ms))
            .fold(f64::INFINITY, f64::min);
        let since = if oldest.is_finite() {
            (oldest / 1000.0).floor() as i64 - 86_400
        } else {
            0
        };
        let since_arg = format!("--since={since}");
        let mut args = vec!["rev-list", "--max-count=400000"];
        if since > 0 {
            args.push(&since_arg);
        }
        args.extend([oid.as_str(), "--"]);
        let opts = RunOpts {
            max_buffer: Some(64 * MB),
            ..Default::default()
        };
        let out = self.git(&args, opts).await.ok()?;
        let set: HashSet<&str> = out.split('\n').filter(|l| !l.is_empty()).collect();
        Some(hashes.iter().map(|h| set.contains(h.as_str())).collect())
    }

    /// The nearest tag that contains each commit (name-rev over tags), 150 at a time.
    async fn tag_labels(&self, hashes: &[String]) -> Vec<Option<Released>> {
        static CARET0: Lazy<Regex> = Lazy::new(|| Regex::new(r"\^0$").unwrap());
        static REST: Lazy<Regex> =
            Lazy::new(|| Regex::new(&format!("[~^]{}*$", js::JS_DOT)).unwrap());
        let mut result = Vec::new();
        for chunk in hashes.chunks(150) {
            let mut args = vec!["name-rev", "--name-only", "--tags"];
            args.extend(chunk.iter().map(String::as_str));
            let Ok(out) = self.out(&args).await else {
                break;
            };
            let lines: Vec<&str> = out.split('\n').map(js::trim).collect();
            for k in 0..chunk.len() {
                let n = lines.get(k).copied().unwrap_or("");
                if n.is_empty() || n == "undefined" {
                    result.push(None);
                    continue;
                }
                let name = n.strip_prefix("tags/").unwrap_or(n);
                let name = CARET0.replace(name, "").into_owned();
                let tag = REST.replace(&name, "").into_owned();
                result.push(Some(Released {
                    exact: tag == name,
                    tag,
                }));
            }
        }
        result
    }

    /// Names each commit after the branch it was made on (name-rev; merge subjects for merged branches).
    async fn branch_labels(&self, hashes: &[String]) -> Result<Vec<Option<String>>, GitError> {
        let mut names: Vec<String> = Vec::new();
        for chunk in hashes.chunks(150) {
            let mut args = vec![
                "name-rev",
                "--name-only",
                "--refs=refs/heads/*",
                "--refs=refs/remotes/*",
                "--exclude=refs/remotes/*/HEAD",
            ];
            args.extend(chunk.iter().map(String::as_str));
            let out = self.out(&args).await?;
            let lines: Vec<&str> = out.split('\n').map(js::trim).collect();
            for k in 0..chunk.len() {
                names.push(lines.get(k).copied().unwrap_or("").to_string());
            }
        }
        let parsed: Vec<parsers::NameRev> = names.iter().map(|n| parse_name_rev(n)).collect();
        let mut merge_revs: Vec<String> = Vec::new();
        for p in &parsed {
            if let Some(r) = p.merge_rev.as_deref() {
                if !r.is_empty() && !r.starts_with('-') && !merge_revs.iter().any(|x| x == r) {
                    merge_revs.push(r.to_string());
                }
            }
        }
        let mut subjects: HashMap<String, String> = HashMap::new();
        for chunk in merge_revs.chunks(100) {
            let mut args = vec!["show", "-s", "--format=%s%x1e"];
            args.extend(chunk.iter().map(String::as_str));
            args.push("--");
            let out = self.out(&args).await.unwrap_or_default();
            for (k, subj) in out.split('\u{1e}').map(js::trim).enumerate() {
                if k < chunk.len() {
                    subjects.insert(chunk[k].clone(), subj.to_string());
                }
            }
        }
        Ok(parsed
            .into_iter()
            .map(|p| {
                let merged = p.merge_rev.as_deref().and_then(|r| {
                    branch_from_merge_subject(subjects.get(r).map(String::as_str).unwrap_or(""))
                });
                merged.or(p.tip)
            })
            .collect())
    }

    /// Branch, merged-into-main and release labels for commits already on screen.
    pub async fn graph_decorate(&self, hashes: &[String]) -> R<Map<String, Value>> {
        if hashes.is_empty() {
            return Ok(Map::new());
        }
        let mut args = vec!["show", "-s", "--format=%H%x1f%cI"];
        args.extend(hashes.iter().map(String::as_str));
        args.push("--");
        let out = self.out(&args).await?;
        let mut stubs: Vec<LabeledCommit> = out
            .split('\n')
            .filter_map(|l| {
                let mut f = l.split('\u{1f}');
                let hash = f.next().filter(|h| !h.is_empty())?;
                Some(LabeledCommit::new(GraphCommit {
                    hash: Some(hash.to_string()),
                    short_hash: Some(js::slice_utf16(hash, 7)),
                    parents: vec![],
                    author: Some(String::new()),
                    email: Some(String::new()),
                    date: f.next().map(str::to_string),
                    subject: String::new(),
                    refs: vec![],
                }))
            })
            .collect();
        let main = self.main_ref().await;
        self.label(&mut stubs, main.as_deref()).await;
        let mut res = Map::new();
        for c in stubs {
            let label = GraphLabel {
                branch: c.branch.clone(),
                merged: c.merged,
                released_in: c.released_in.clone(),
            };
            res.insert(
                c.hash().to_string(),
                serde_json::to_value(label).expect("serializable"),
            );
        }
        Ok(res)
    }

    pub(crate) async fn stat_between(
        &self,
        from: &str,
        to: &str,
    ) -> Result<Vec<CommitStatFile>, GitError> {
        let tail = ["-M", from, to, "--"];
        let num = [&["diff"][..], &SAFE_DIFF[..], &["--numstat", "-z"], &tail].concat();
        let names = [
            &["diff"][..],
            &SAFE_DIFF[..],
            &["--name-status", "-z"],
            &tail,
        ]
        .concat();
        let (a, b) = tokio::join!(self.out(&num), self.out(&names));
        Ok(merge_numstat(&a?, &b?))
    }

    async fn diffs_between(&self, from: &str, to: &str) -> Result<Vec<FileDiff>, GitError> {
        let args = [&["diff"][..], &SAFE_DIFF[..], &["-M", from, to, "--"]].concat();
        let opts = RunOpts {
            max_buffer: Some(200 * MB),
            ..Default::default()
        };
        Ok(parse_unified_diff(
            &self.git(&args, opts).await?,
            Some(5000.0),
        ))
    }

    /// Full details of one commit, with per-file stats and the diff against its first parent.
    pub async fn commit_details(&self, hash: &str) -> R<CommitDetails> {
        static TAIL: Lazy<Regex> =
            Lazy::new(|| Regex::new(&format!(r"\x1e[{}]*$", js::JS_SPACE_CLASS)).unwrap());
        assert_oid(hash)?;
        let format = format!("--format={GRAPH_FIELDS}%x1f%B%x1f%cn%x1f%cI%x1e");
        let meta = self
            .out(&["show", "-s", "--decorate=short", &format, hash, "--"])
            .await?;
        let meta = TAIL.replace(&meta, "");
        let fields: Vec<&str> = meta.split('\u{1f}').collect();
        let head = format!("{}\u{1e}", fields[..fields.len().min(8)].join("\u{1f}"));
        let Some(base) = parse_graph_log(&head).into_iter().next() else {
            return Err(GitError::unexpected("Cannot read properties of undefined").into());
        };
        let body = js::trim(fields.get(8).copied().unwrap_or("")).to_string();
        let parent = base.parents.first().cloned().unwrap_or(EMPTY_TREE.into());
        let (files, diffs) = tokio::join!(
            self.stat_between(&parent, hash),
            self.diffs_between(&parent, hash)
        );
        let (files, diffs) = (files?, diffs?);
        let (additions, deletions) = sums(&files);
        let body = match body.strip_prefix(base.subject.as_str()) {
            Some(rest) => js::trim(rest).to_string(),
            None => body,
        };
        Ok(CommitDetails {
            committer: fields
                .get(9)
                .map(|s| s.to_string())
                .or(base.author.clone())
                .unwrap_or_default(),
            committer_date: js::trim(
                fields
                    .get(10)
                    .copied()
                    .or(base.date.as_deref())
                    .unwrap_or(""),
            )
            .to_string(),
            is_merge: base.parents.len() > 1,
            commit: base,
            body,
            files,
            additions,
            deletions,
            diffs,
        })
    }

    pub async fn compare_commits(&self, from: &str, to: &str) -> R<CompareResult> {
        assert_oid(from)?;
        assert_oid(to)?;
        let format = format!("--format={GRAPH_FORMAT}");
        let a = parse_graph_log(&self.out(&["show", "-s", &format, from, "--"]).await?);
        let b = parse_graph_log(&self.out(&["show", "-s", &format, to, "--"]).await?);
        let files = self.stat_between(from, to).await?;
        let diffs = self.diffs_between(from, to).await?;
        let (additions, deletions) = sums(&files);
        Ok(CompareResult {
            from: a.into_iter().next(),
            to: b.into_iter().next(),
            files,
            additions,
            deletions,
            diffs,
        })
    }

    /// Content of a file at a commit (read-only viewer; never written to disk).
    pub async fn file_at_commit(&self, hash: &str, rel: &str) -> R<FileAtCommit> {
        assert_oid(hash)?;
        let p = sanitize_repo_path(rel)?;
        let opts = RunOpts {
            max_buffer: Some(8 * MB),
            ..Default::default()
        };
        let spec = format!("{hash}:{p}");
        let Ok(out) = self.git(&["cat-file", "-p", &spec], opts).await else {
            return Err(app(
                "file-missing",
                "File Not in This Commit",
                format!("{p} does not exist in commit {}.", &hash[..8]),
            ));
        };
        let binary = parsers::looks_binary(out.as_bytes());
        let max = MB;
        let truncated = out.encode_utf16().count() > max;
        Ok(FileAtCommit {
            path: p,
            hash: hash.to_string(),
            content: if binary {
                String::new()
            } else {
                js::slice_utf16(&out, max)
            },
            binary,
            truncated,
        })
    }

    /// Who last changed each line of `rel` at `rev` (`git blame --porcelain`).
    pub async fn blame(&self, rev: &str, rel: &str) -> R<BlameInfo> {
        assert_revision(rev)?;
        let p = sanitize_repo_path(rel)?;
        let opts = RunOpts {
            max_buffer: Some(32 * MB),
            ..Default::default()
        };
        match self
            .git(&["blame", "--porcelain", rev, "--", &p], opts)
            .await
        {
            Ok(out) => Ok(parse_blame_porcelain(&out)),
            Err(_) => Err(app(
                "blame-failed",
                "No Line History",
                format!("Line history for {p} at {rev} is not available."),
            )),
        }
    }
}

/// `git blame --porcelain` → a commit id per line plus the details of each commit.
pub fn parse_blame_porcelain(out: &str) -> BlameInfo {
    static HEAD: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"^([0-9a-f]{40,64}) [0-9]+ ([0-9]+)(?: [0-9]+)?$").unwrap());
    static MAIL: Lazy<Regex> = Lazy::new(|| Regex::new(r"^<|>$").unwrap());
    #[derive(Default)]
    struct Draft {
        author: Option<String>,
        email: Option<String>,
        time: Option<f64>,
        summary: Option<String>,
    }
    let mut lines = Vec::new();
    let mut commits = Map::new();
    let mut cur: Option<String> = None;
    let mut draft = Draft::default();
    for raw in out.split('\n') {
        if let Some(m) = HEAD.captures(raw) {
            let id = m[1].to_string();
            if !commits.contains_key(&id) {
                draft = Draft::default();
            }
            cur = Some(id);
            continue;
        }
        let Some(c) = cur.as_ref() else { continue };
        if raw.starts_with('\t') {
            if !commits.contains_key(c) {
                let date = match draft.time {
                    Some(t) if t != 0.0 && !t.is_nan() && t > 0.0 => {
                        iso_millis(UNIX_EPOCH + Duration::from_millis((t * 1000.0) as u64))
                    }
                    _ => String::new(),
                };
                commits.insert(
                    c.clone(),
                    serde_json::json!({
                        "author": draft.author.clone().unwrap_or_else(|| "Unknown".into()),
                        "email": draft.email.clone().unwrap_or_default(),
                        "date": date,
                        "summary": draft.summary.clone().unwrap_or_default(),
                    }),
                );
            }
            lines.push(c.clone());
            continue;
        }
        if commits.contains_key(c) {
            continue;
        }
        let (key, val) = match raw.find(' ') {
            Some(i) => (&raw[..i], &raw[i + 1..]),
            None => (raw, ""),
        };
        match key {
            "author" => draft.author = Some(val.to_string()),
            "author-mail" => draft.email = Some(MAIL.replace_all(val, "").into_owned()),
            "author-time" => draft.time = Some(js::number(val)),
            "summary" => draft.summary = Some(val.to_string()),
            _ => {}
        }
    }
    BlameInfo { lines, commits }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_parse_matches_date_parse() {
        assert_eq!(parse_iso_ms("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(
            parse_iso_ms("2024-01-01T01:00:00+01:00"),
            Some(1_704_067_200_000.0)
        );
        assert_eq!(parse_iso_ms("nope"), None);
    }

    #[test]
    fn repo_paths() {
        assert_eq!(sanitize_repo_path("a/../b.txt").unwrap(), "a/../b.txt");
        for bad in [
            "",
            "../x",
            "a/..",
            "/etc",
            "C:x",
            ".git/config",
            "a/.GIT/x",
            "a\0b",
        ] {
            assert!(sanitize_repo_path(bad).is_err(), "{bad:?}");
        }
    }
}
