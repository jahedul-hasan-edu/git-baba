//! Read-only views from src/main/git/GitService.ts: a file's diff, worktrees, what a branch adds
//! (branchChanges / mergeForecast) and the code browser (any branch, tag or commit, or the
//! working folder on disk).

use super::history::{
    app, assert_revision, resolve_inside_repo, sanitize_repo_path, HistoryError, EMPTY_TREE, R,
};
use super::parsers::{
    self, parse_graph_log, parse_grep, parse_ls_tree, parse_unified_diff, synthesize_added_diff,
    CodeEntry, CodeSearchHit, CommitStatFile, FileDiff, GraphCommit, GRAPH_FORMAT,
};
use super::runner::{run_git_bytes, GitError, RunOpts};
use super::service::GitService;
use crate::js;
use base64::Engine;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};

const SAFE_DIFF: [&str; 3] = ["--no-ext-diff", "--no-textconv", "--no-color"];
const MB: usize = 1024 * 1024;
const MAX_FILE_PREVIEW: u64 = 2 * MB as u64;

fn unexpected(e: std::io::Error) -> HistoryError {
    HistoryError::Git(GitError::unexpected(e.to_string()))
}

fn big(n: usize) -> RunOpts {
    RunOpts {
        max_buffer: Some(n * MB),
        ..Default::default()
    }
}

/// `Number(x) || 0` on one field of `rev-list --left-right --count` output.
fn count_or_zero(v: Option<&&str>) -> f64 {
    let n = v.map(|s| js::number(s)).unwrap_or(f64::NAN);
    if n.is_nan() {
        0.0
    } else {
        n
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub path: String,
    pub head: Option<String>,
    pub branch: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BranchChanges {
    pub branch: String,
    pub base: String,
    pub merge_base: Option<String>,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub ahead: f64,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub behind: f64,
    pub commits: Vec<GraphCommit>,
    pub files: Vec<CommitStatFile>,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub additions: f64,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub deletions: f64,
    pub diffs: Vec<FileDiff>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MergeForecast {
    pub branch: String,
    pub base: String,
    pub related: bool,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub ahead: f64,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub behind: f64,
    pub files: Vec<Option<String>>,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub additions: f64,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub deletions: f64,
    pub last_date: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct LastCommit {
    pub hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CodeInfo {
    pub r#ref: String,
    pub current: Option<String>,
    pub default_branch: Option<String>,
    pub branches: Vec<String>,
    pub remote_branches: Vec<String>,
    pub tags: Vec<String>,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub commit_count: f64,
    pub last_commit: Option<LastCommit>,
    pub languages: Map<String, Value>,
    pub readme: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct SearchResult {
    pub files: Vec<String>,
    pub hits: Vec<CodeSearchHit>,
    pub truncated: bool,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileBytes {
    pub path: String,
    #[serde(serialize_with = "js::serialize_js_number")]
    pub size: f64,
    pub base64: String,
    pub too_large: bool,
}

#[derive(Serialize, Debug)]
pub struct FileCommit {
    pub hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub subject: String,
}

/// `src/shared/languages.ts` languageOf: extension → language, vendored paths excluded.
pub fn language_of(path: &str) -> Option<&'static str> {
    static VENDORED: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)(^|/)(node_modules|vendor|dist|build|out|\.next|coverage|third_party|bower_components)/|\.min\.(js|css)$|(^|/)(package-lock\.json|yarn\.lock|pnpm-lock\.yaml)$").unwrap()
    });
    const BY_EXT: &[(&str, &str)] = &[
        ("ts", "TypeScript"),
        ("tsx", "TypeScript"),
        ("mts", "TypeScript"),
        ("cts", "TypeScript"),
        ("js", "JavaScript"),
        ("jsx", "JavaScript"),
        ("mjs", "JavaScript"),
        ("cjs", "JavaScript"),
        ("py", "Python"),
        ("rb", "Ruby"),
        ("go", "Go"),
        ("rs", "Rust"),
        ("java", "Java"),
        ("kt", "Kotlin"),
        ("kts", "Kotlin"),
        ("scala", "Scala"),
        ("c", "C"),
        ("h", "C"),
        ("cc", "C++"),
        ("cpp", "C++"),
        ("cxx", "C++"),
        ("hpp", "C++"),
        ("hh", "C++"),
        ("cs", "C#"),
        ("fs", "F#"),
        ("swift", "Swift"),
        ("m", "Objective-C"),
        ("mm", "Objective-C++"),
        ("php", "PHP"),
        ("pl", "Perl"),
        ("lua", "Lua"),
        ("r", "R"),
        ("dart", "Dart"),
        ("ex", "Elixir"),
        ("exs", "Elixir"),
        ("erl", "Erlang"),
        ("hs", "Haskell"),
        ("clj", "Clojure"),
        ("zig", "Zig"),
        ("nim", "Nim"),
        ("html", "HTML"),
        ("htm", "HTML"),
        ("css", "CSS"),
        ("scss", "SCSS"),
        ("sass", "Sass"),
        ("less", "Less"),
        ("vue", "Vue"),
        ("svelte", "Svelte"),
        ("astro", "Astro"),
        ("sh", "Shell"),
        ("bash", "Shell"),
        ("zsh", "Shell"),
        ("ps1", "PowerShell"),
        ("psm1", "PowerShell"),
        ("bat", "Batchfile"),
        ("cmd", "Batchfile"),
        ("sql", "SQL"),
        ("graphql", "GraphQL"),
        ("gql", "GraphQL"),
        ("proto", "Protocol Buffer"),
        ("tf", "HCL"),
        ("hcl", "HCL"),
        ("dockerfile", "Dockerfile"),
        ("makefile", "Makefile"),
        ("sol", "Solidity"),
        ("ipynb", "Jupyter Notebook"),
        ("groovy", "Groovy"),
        ("gradle", "Groovy"),
        ("vb", "Visual Basic"),
        ("jl", "Julia"),
        ("ml", "OCaml"),
        ("elm", "Elm"),
    ];
    if VENDORED.is_match(path) {
        return None;
    }
    let base = path.rsplit('/').next().unwrap_or("").to_lowercase();
    if base == "dockerfile" || base.starts_with("dockerfile.") {
        return Some("Dockerfile");
    }
    if base == "makefile" {
        return Some("Makefile");
    }
    match base.rfind('.') {
        Some(dot) if dot > 0 => {
            let ext = &base[dot + 1..];
            BY_EXT.iter().find(|(e, _)| *e == ext).map(|(_, l)| *l)
        }
        _ => None,
    }
}

impl GitService {
    pub async fn diff_file(&self, rel: &str, area: &str) -> R<Option<FileDiff>> {
        let p = sanitize_repo_path(rel)?;
        if area == "untracked" {
            let full = self.root().join(resolve_inside_repo(&p)?.join("/"));
            let meta = std::fs::metadata(&full).map_err(unexpected)?;
            if !meta.is_file() {
                return Ok(Some(synthesize_added_diff(&p, "", false)));
            }
            if meta.len() > MAX_FILE_PREVIEW {
                let mut d = synthesize_added_diff(&p, "", false);
                d.truncated = Some(true);
                return Ok(Some(d));
            }
            let buf = std::fs::read(&full).map_err(unexpected)?;
            let binary = parsers::looks_binary(&buf);
            let text = if binary {
                String::new()
            } else {
                String::from_utf8_lossy(&buf).into_owned()
            };
            return Ok(Some(synthesize_added_diff(&p, &text, binary)));
        }
        let mut args = vec!["diff"];
        args.extend(SAFE_DIFF);
        args.push("-M");
        if area == "staged" {
            args.push("--cached");
        }
        args.extend(["--", p.as_str()]);
        Ok(parse_unified_diff(&self.out(&args).await?, None)
            .into_iter()
            .next())
    }

    pub async fn worktrees(&self) -> Vec<Worktree> {
        let out = self
            .out(&["worktree", "list", "--porcelain"])
            .await
            .unwrap_or_default();
        out.split("\n\n")
            .map(js::trim)
            .filter(|b| !b.is_empty())
            .map(|b| {
                let get = |k: &str| {
                    let prefix = format!("{k} ");
                    b.split('\n')
                        .find(|l| l.starts_with(&prefix))
                        .map(|l| l[prefix.len()..].to_string())
                };
                Worktree {
                    path: get("worktree").unwrap_or_default(),
                    head: get("HEAD"),
                    branch: get("branch").map(|b| {
                        b.strip_prefix("refs/heads/")
                            .map(str::to_string)
                            .unwrap_or(b)
                    }),
                }
            })
            .collect()
    }

    pub async fn merge_base(&self, a: &str, b: &str) -> R<Option<String>> {
        assert_revision(a)?;
        assert_revision(b)?;
        let opts = RunOpts {
            ok_exit_codes: vec![1],
            ..Default::default()
        };
        let (out, code) = self.git_full(&["merge-base", a, b], opts).await?;
        let t = js::trim(&out);
        Ok((code == 0 && !t.is_empty()).then(|| t.to_string()))
    }

    async fn left_right(&self, base_oid: &str, head: &str) -> R<(f64, f64)> {
        let range = format!("{base_oid}...{head}");
        let out = self
            .out(&["rev-list", "--left-right", "--count", &range, "--"])
            .await?;
        let parts: Vec<&str> = js::trim(&out)
            .split(js::is_js_space)
            .filter(|s| !s.is_empty())
            .collect();
        Ok((count_or_zero(parts.first()), count_or_zero(parts.get(1))))
    }

    /// What `branch` adds on top of `base` (default: the main branch).
    pub async fn branch_changes(&self, branch: &str, base: Option<&str>) -> R<BranchChanges> {
        assert_revision(branch)?;
        let b = match base {
            Some(b) => b.to_string(),
            None => self.main_ref().await.ok_or_else(|| {
                app(
                    "no-base",
                    "No Main Branch",
                    "Could not find a main branch to compare with. Choose a base branch.",
                )
            })?,
        };
        assert_revision(&b)?;
        let head = self.try_rev_parse(&format!("{branch}^{{commit}}")).await;
        let base_oid = self.try_rev_parse(&format!("{b}^{{commit}}")).await;
        let Some(head) = head else {
            return Err(app(
                "invalid-revision",
                "Branch Not Found",
                format!("{branch} does not exist."),
            ));
        };
        let Some(base_oid) = base_oid else {
            return Err(app(
                "invalid-revision",
                "Branch Not Found",
                format!("{b} does not exist."),
            ));
        };
        let merge_base = self.merge_base(&base_oid, &head).await?;
        let (behind, ahead) = self.left_right(&base_oid, &head).await?;
        let fmt = format!("--format={GRAPH_FORMAT}");
        let not_base = format!("^{base_oid}");
        let commits = parse_graph_log(
            &self
                .out(&[
                    "log",
                    "--decorate=short",
                    &fmt,
                    "--max-count=500",
                    &head,
                    &not_base,
                    "--",
                ])
                .await?,
        );
        let from = merge_base.clone().unwrap_or_else(|| EMPTY_TREE.to_string());
        let files = self.stat_between(&from, &head).await?;
        let mut args = vec!["diff"];
        args.extend(SAFE_DIFF);
        args.extend(["-M", from.as_str(), head.as_str(), "--"]);
        let diffs = parse_unified_diff(&self.git(&args, big(200)).await?, Some(5000.0));
        let (additions, deletions) = files
            .iter()
            .fold((0.0, 0.0), |(a, d), f| (a + f.additions, d + f.deletions));
        Ok(BranchChanges {
            branch: branch.to_string(),
            base: b,
            merge_base,
            ahead,
            behind,
            commits,
            files,
            additions,
            deletions,
            diffs,
        })
    }

    /// Light preview of merging `branch` into `base`: commit counts and touched files, no diffs.
    pub async fn merge_forecast(&self, branch: &str, base: &str) -> R<MergeForecast> {
        assert_revision(branch)?;
        assert_revision(base)?;
        let head = self.try_rev_parse(&format!("{branch}^{{commit}}")).await;
        let base_oid = self.try_rev_parse(&format!("{base}^{{commit}}")).await;
        let (Some(head), Some(base_oid)) = (head.clone(), base_oid) else {
            let missing = if head.is_some() { base } else { branch };
            return Err(app(
                "invalid-revision",
                "Branch Not Found",
                format!("{missing} does not exist."),
            ));
        };
        let merge_base = self.merge_base(&base_oid, &head).await?;
        let (behind, ahead) = self.left_right(&base_oid, &head).await?;
        let files = if ahead != 0.0 {
            self.stat_between(merge_base.as_deref().unwrap_or(EMPTY_TREE), &head)
                .await?
        } else {
            vec![]
        };
        let last = self
            .out(&["log", "-1", "--format=%cI", &head, "--"])
            .await?;
        let last = js::trim(&last);
        let (additions, deletions) = files
            .iter()
            .fold((0.0, 0.0), |(a, d), f| (a + f.additions, d + f.deletions));
        Ok(MergeForecast {
            branch: branch.to_string(),
            base: base.to_string(),
            related: merge_base.is_some(),
            ahead,
            behind,
            files: files.into_iter().map(|f| f.path).collect(),
            additions,
            deletions,
            last_date: (!last.is_empty()).then(|| last.to_string()),
        })
    }

    // ---------------- code browser ----------------

    /// Commit id of a branch, tag or commit chosen in the code browser.
    pub async fn code_commit(&self, r: &str) -> R<String> {
        assert_revision(r)?;
        self.try_rev_parse(&format!("{r}^{{commit}}"))
            .await
            .ok_or_else(|| {
                app(
                    "invalid-revision",
                    "Branch Not Found",
                    format!("{r} does not exist in this repository."),
                )
            })
    }

    fn clean_dir(dir: &str) -> R<String> {
        let d = dir.replace('\\', "/");
        let d = d.trim_matches('/').to_string();
        if !d.is_empty() {
            sanitize_repo_path(&d)?;
        }
        Ok(d)
    }

    pub async fn code_tree(&self, r: &str, dir: &str) -> R<Vec<CodeEntry>> {
        if !self.has_head().await {
            return Ok(vec![]);
        }
        let oid = self.code_commit(r).await?;
        let d = Self::clean_dir(dir)?;
        let spec = if d.is_empty() {
            oid.clone()
        } else {
            format!("{oid}:{d}")
        };
        match self.git(&["ls-tree", "-z", "-l", &spec], big(32)).await {
            Ok(out) => Ok(parse_ls_tree(&out, &d)),
            Err(_) => Err(app(
                "file-missing",
                "Folder Not Found",
                format!("{d} does not exist on {r}."),
            )),
        }
    }

    /// A folder on disk, with what .gitignore excludes marked.
    pub async fn local_tree(&self, dir: &str) -> R<Vec<CodeEntry>> {
        let d = dir.replace('\\', "/").trim_matches('/').to_string();
        let full = if d.is_empty() {
            self.root().to_path_buf()
        } else {
            self.root().join(resolve_inside_repo(&d)?.join("/"))
        };
        let missing = || {
            let what = if d.is_empty() {
                "The repository folder"
            } else {
                d.as_str()
            };
            app(
                "file-missing",
                "Folder Not Found",
                format!("{what} does not exist on disk."),
            )
        };
        let items = std::fs::read_dir(full).map_err(|_| missing())?;
        let mut entries = Vec::new();
        for it in items.flatten() {
            let name = it.file_name().to_string_lossy().into_owned();
            let Ok(t) = it.file_type() else { continue };
            if name.to_lowercase() == ".git" {
                continue;
            }
            let kind = if t.is_symlink() {
                "symlink"
            } else if t.is_dir() {
                "dir"
            } else {
                "file"
            };
            let path = if d.is_empty() {
                name.clone()
            } else {
                format!("{d}/{name}")
            };
            let size = (kind == "file")
                .then(|| std::fs::symlink_metadata(it.path()).ok())
                .flatten()
                .map(|m| m.len() as f64);
            entries.push(CodeEntry {
                name,
                path,
                kind,
                size,
                ignored: false,
            });
        }
        if !entries.is_empty() {
            let names: String = entries.iter().map(|e| format!("{}\0", e.path)).collect();
            let opts = RunOpts {
                input: Some(names),
                ok_exit_codes: vec![1],
                ..Default::default()
            };
            let out = self
                .git(&["check-ignore", "-z", "--stdin"], opts)
                .await
                .unwrap_or_default();
            let ignored: std::collections::HashSet<&str> = out
                .split('\0')
                .map(|f| f.strip_suffix('/').unwrap_or(f))
                .collect();
            for e in &mut entries {
                e.ignored = ignored.contains(e.path.as_str());
            }
        }
        entries.sort_by(|a, b| {
            (b.kind == "dir")
                .cmp(&(a.kind == "dir"))
                .then_with(|| js::locale_compare(&a.name, &b.name))
        });
        Ok(entries)
    }

    pub async fn code_last_commits(&self, r: &str, paths: &[String]) -> R<Map<String, Value>> {
        let oid = self.code_commit(r).await?;
        let mut queue = Vec::new();
        for p in paths.iter().take(200) {
            queue.push(sanitize_repo_path(p)?);
        }
        let mut out = Map::new();
        for p in queue {
            let line = self
                .out(&[
                    "log",
                    "-1",
                    "--format=%H%x1f%s%x1f%an%x1f%aI",
                    &oid,
                    "--",
                    &p,
                ])
                .await
                .unwrap_or_default();
            let f: Vec<&str> = js::trim(&line).split('\u{1f}').collect();
            let v = if f[0].is_empty() {
                Value::Null
            } else {
                serde_json::json!({
                    "hash": f[0],
                    "subject": f.get(1).copied().unwrap_or(""),
                    "author": f.get(2).copied().unwrap_or(""),
                    "date": f.get(3).copied().unwrap_or(""),
                })
            };
            out.insert(p, v);
        }
        Ok(out)
    }

    pub async fn code_file(&self, r: &str, rel: &str) -> R<super::history::FileAtCommit> {
        let oid = self.code_commit(r).await?;
        self.file_at_commit(&oid, rel).await
    }

    /// A file in the working folder (up to 1 MB of it).
    pub async fn local_file(&self, rel: &str) -> R<super::history::FileAtCommit> {
        let parts = resolve_inside_repo(rel)?;
        let p = parts.join("/");
        let full = self.root().join(&p);
        let missing = || {
            app(
                "file-missing",
                "File Not Found",
                format!("{p} is not a file on disk."),
            )
        };
        let meta = std::fs::symlink_metadata(&full).map_err(|_| missing())?;
        if !meta.is_file() {
            return Err(missing());
        }
        let max = MB as u64;
        let mut buf = Vec::new();
        {
            use std::io::Read;
            let f = std::fs::File::open(&full).map_err(unexpected)?;
            f.take(meta.len().min(max))
                .read_to_end(&mut buf)
                .map_err(unexpected)?;
        }
        let binary = parsers::looks_binary(&buf);
        Ok(super::history::FileAtCommit {
            path: p,
            hash: String::new(),
            content: if binary {
                String::new()
            } else {
                String::from_utf8_lossy(&buf).into_owned()
            },
            binary,
            truncated: meta.len() > max,
        })
    }

    pub async fn code_search(&self, r: &str, query: &str) -> R<SearchResult> {
        let oid = self.code_commit(r).await?;
        let q = query.to_lowercase();
        let all = self
            .git(&["ls-tree", "-r", "-z", "--name-only", &oid], big(64))
            .await?;
        let files: Vec<String> = all
            .split('\0')
            .filter(|f| !f.is_empty() && f.to_lowercase().contains(&q))
            .take(100)
            .map(str::to_string)
            .collect();
        let opts = RunOpts {
            ok_exit_codes: vec![1],
            max_buffer: Some(32 * MB),
            ..Default::default()
        };
        let res = self
            .git(
                &[
                    "grep",
                    "-n",
                    "-z",
                    "-I",
                    "-F",
                    "-i",
                    "--no-color",
                    "-e",
                    query,
                    &oid,
                    "--",
                ],
                opts,
            )
            .await
            .ok();
        let g = parse_grep(res.as_deref().unwrap_or(""), 500.0);
        Ok(SearchResult {
            files,
            hits: g.hits,
            truncated: g.truncated || res.is_none(),
        })
    }

    /// File names (tracked, untracked and ignored) and text (tracked and untracked) in the working folder.
    pub async fn local_search(&self, query: &str) -> R<SearchResult> {
        let q = query.to_lowercase();
        let (kept, ignored) = tokio::join!(
            self.git(
                &[
                    "ls-files",
                    "-z",
                    "--cached",
                    "--others",
                    "--exclude-standard"
                ],
                big(64)
            ),
            self.git(
                &[
                    "ls-files",
                    "-z",
                    "--others",
                    "--ignored",
                    "--exclude-standard",
                    "--directory"
                ],
                big(16)
            ),
        );
        let (kept, ignored) = (kept.unwrap_or_default(), ignored.unwrap_or_default());
        let mut seen = std::collections::HashSet::new();
        let mut all = Vec::new();
        for f in kept
            .split('\0')
            .chain(ignored.split('\0'))
            .filter(|f| !f.is_empty())
        {
            let f = f.strip_suffix('/').unwrap_or(f);
            if seen.insert(f.to_string()) {
                all.push(f.to_string());
            }
        }
        let files = all
            .into_iter()
            .filter(|f| f.to_lowercase().contains(&q))
            .take(100)
            .collect();
        let opts = RunOpts {
            ok_exit_codes: vec![1],
            max_buffer: Some(32 * MB),
            ..Default::default()
        };
        let res = self
            .git(
                &[
                    "grep",
                    "-n",
                    "-z",
                    "-I",
                    "-F",
                    "-i",
                    "--no-color",
                    "--untracked",
                    "-e",
                    query,
                    "--",
                ],
                opts,
            )
            .await
            .ok();
        let g = parse_grep(res.as_deref().unwrap_or(""), 500.0);
        Ok(SearchResult {
            files,
            hits: g.hits,
            truncated: g.truncated || res.is_none(),
        })
    }

    pub async fn code_info(&self, r: Option<&str>) -> R<CodeInfo> {
        static README: Lazy<Regex> =
            Lazy::new(|| Regex::new(r"(?i)^readme(\.(md|markdown|txt|rst))?$").unwrap());
        static MD: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\.md$").unwrap());
        let refs = self.graph_refs().await?;
        let main = self.main_ref().await;
        let default_branch =
            main.map(|m| m.strip_prefix("origin/").map(str::to_string).unwrap_or(m));
        let chosen = r
            .map(str::to_string)
            .or_else(|| refs.current.clone())
            .or_else(|| default_branch.clone())
            .or_else(|| refs.branches.first().cloned())
            .unwrap_or_else(|| "HEAD".into());
        let mut info = CodeInfo {
            r#ref: chosen.clone(),
            current: refs.current,
            default_branch,
            branches: refs.branches,
            remote_branches: refs.remotes,
            tags: refs.tags,
            commit_count: 0.0,
            last_commit: None,
            languages: Map::new(),
            readme: None,
        };
        if !self.has_head().await {
            return Ok(info);
        }
        let oid = self.code_commit(&chosen).await?;
        let a1 = ["rev-list", "--count", oid.as_str(), "--"];
        let a2 = [
            "log",
            "-1",
            "--format=%H%x1f%s%x1f%an%x1f%aI",
            oid.as_str(),
            "--",
        ];
        let a3 = ["ls-tree", "-r", "-z", "-l", oid.as_str()];
        let (count, last, tree) =
            tokio::join!(self.out(&a1), self.out(&a2), self.git(&a3, big(128)));
        let (count, last, tree) = (count?, last?, tree?);
        let f: Vec<&str> = js::trim(&last).split('\u{1f}').collect();
        let mut languages: Vec<(String, f64)> = Vec::new();
        let mut readme: Option<String> = None;
        for e in parse_ls_tree(&tree, "") {
            if e.kind != "file" {
                continue;
            }
            if !e.path.contains('/')
                && README.is_match(&e.name)
                && (readme.is_none() || MD.is_match(&e.name))
            {
                readme = Some(e.path.clone());
            }
            if let (Some(lang), Some(size)) = (
                language_of(&e.path),
                e.size.filter(|s| *s != 0.0 && !s.is_nan()),
            ) {
                match languages.iter_mut().find(|(l, _)| l == lang) {
                    Some((_, n)) => *n += size,
                    None => languages.push((lang.to_string(), size)),
                }
            }
        }
        let n = js::number(js::trim(&count));
        info.commit_count = if n.is_nan() { 0.0 } else { n };
        info.last_commit = (!f[0].is_empty()).then(|| LastCommit {
            hash: f[0].to_string(),
            subject: f.get(1).map(|s| s.to_string()),
            author: f.get(2).map(|s| s.to_string()),
            date: f.get(3).map(|s| s.to_string()),
        });
        info.languages = languages
            .into_iter()
            .map(|(l, n)| (l, serde_json::to_value(n as i64).unwrap_or(Value::Null)))
            .collect();
        info.readme = readme;
        Ok(info)
    }

    /// The bytes of a file at a branch/tag/commit, or in the working copy (`r` None); up to 30 MB.
    pub async fn file_bytes(&self, r: Option<&str>, rel: &str) -> R<FileBytes> {
        let max: u64 = 30 * MB as u64;
        let p = sanitize_repo_path(rel)?;
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let Some(r) = r else {
            let full = self.root().join(resolve_inside_repo(&p)?.join("/"));
            let missing = || {
                app(
                    "file-missing",
                    "File Not Found",
                    format!("{p} is not in your working copy."),
                )
            };
            let meta = std::fs::metadata(&full).map_err(|_| missing())?;
            if !meta.is_file() {
                return Err(missing());
            }
            if meta.len() > max {
                return Ok(FileBytes {
                    path: p,
                    size: meta.len() as f64,
                    base64: String::new(),
                    too_large: true,
                });
            }
            let bytes = std::fs::read(&full).map_err(unexpected)?;
            return Ok(FileBytes {
                path: p,
                size: meta.len() as f64,
                base64: b64(&bytes),
                too_large: false,
            });
        };
        let oid = self.code_commit(r).await?;
        let spec = format!("{oid}:{p}");
        let Ok(size_out) = self.out(&["cat-file", "-s", &spec]).await else {
            return Err(app(
                "file-missing",
                "File Not in This Commit",
                format!("{p} does not exist at {r}."),
            ));
        };
        let size = js::number(js::trim(&size_out));
        let size = if size.is_nan() { 0.0 } else { size };
        if size > max as f64 {
            return Ok(FileBytes {
                path: p,
                size,
                base64: String::new(),
                too_large: true,
            });
        }
        let opts = RunOpts {
            max_buffer: Some(max as usize + 1024),
            ..Default::default()
        };
        let (bytes, _) = run_git_bytes(
            self.root(),
            &["cat-file", "blob", &spec],
            RunOpts {
                run_hooks: self.runs_hooks(),
                ..opts
            },
        )
        .await?;
        Ok(FileBytes {
            path: p,
            size,
            base64: b64(&bytes),
            too_large: false,
        })
    }

    /// Every commit that changed a file (following renames), newest first; merges skipped.
    pub async fn file_history(&self, rev: Option<&str>, rel: &str) -> R<Vec<FileCommit>> {
        if let Some(r) = rev {
            assert_revision(r)?;
        }
        let p = sanitize_repo_path(rel)?;
        let mut args = vec![
            "log",
            "--follow",
            "--no-merges",
            "--max-count=2000",
            "--format=%H%x1f%an%x1f%ae%x1f%aI%x1f%s",
        ];
        if let Some(r) = rev {
            args.push(r);
        }
        args.extend(["--", p.as_str()]);
        let Ok(out) = self.git(&args, big(16)).await else {
            return Ok(vec![]);
        };
        Ok(out
            .split('\n')
            .filter(|l| !l.is_empty())
            .map(|l| {
                let f: Vec<&str> = l.split('\u{1f}').collect();
                let g = |i: usize| f.get(i).map(|s| s.to_string());
                FileCommit {
                    hash: f[0].to_string(),
                    author: g(1),
                    email: g(2),
                    date: g(3),
                    subject: g(4).unwrap_or_default(),
                }
            })
            .collect())
    }
}
