//! File → Create, Clone and Open existing repository, from the first call to a repository that is
//! ready to work in. Git and GitHub's API are the local stand-ins of scripts/, on their own ports,
//! so this runs next to the other tests.

mod support;

use git_baba_lib::ported::{dispatch, picks, Env};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{commit, fixture, git, Server};

const TOKEN: &str = "gbfix_standin_token_0001";
const API_PORT: &str = "47331";
const ACCOUNT: &str = "acctStand001";

/// One case: its own folder, app data and account. The servers are shared.
struct World {
    root: PathBuf,
    remotes: PathBuf,
    git_base: String,
    env: Env,
}

impl World {
    fn new(root: &Path, git_base: &str, case: &str) -> Self {
        let remotes = root.join("remotes/standin");
        let root = root.join(case);
        for d in ["userData/secrets-tauri/accounts", "home/.ssh"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let key = {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode([7u8; 32])
        };
        let user_data = root.join("userData");
        let a = json!({ "id": ACCOUNT, "login": "standin", "name": null, "orgs": [], "apiBaseUrl": format!("https://127.0.0.1:{API_PORT}/api/v3"), "addedAt": "2026-01-01T00:00:00.000Z", "lastVerifiedAt": "2026-01-01T00:00:00.000Z", "method": "token" });
        let d =
            json!({ "version": 1, "activeAccountId": ACCOUNT, "accounts": [a], "signedOut": [] });
        std::fs::write(user_data.join("accounts.json"), d.to_string()).unwrap();
        std::fs::write(
            user_data.join(format!("secrets-tauri/accounts/{ACCOUNT}.bin")),
            git_baba_lib::secrets::encrypt(&key, TOKEN).unwrap(),
        )
        .unwrap();
        let tls = fixture("fixture-github-tls.json");
        World {
            env: Env {
                version: "0.0.0".into(),
                encryption_available: true,
                user_data,
                op_log: None,
                home: Some(root.join("home")),
                secrets_key: Some(key),
                github_ca: Some(tls["ca"].as_str().unwrap().into()),
                host: None,
                dev_menus: false,
            },
            root,
            remotes,
            git_base: git_base.into(),
        }
    }

    async fn call(&self, channel: &str, req: Value) -> Value {
        dispatch(channel, &req, &self.env)
            .await
            .unwrap_or_else(|| panic!("{channel} is not answered"))
    }

    async fn ok(&self, channel: &str, req: Value) -> Value {
        let r = self.call(channel, req).await;
        assert_eq!(r["ok"], true, "{channel}: {}", r["error"]);
        r["data"].clone()
    }

    async fn error(&self, channel: &str, req: Value) -> String {
        let r = self.call(channel, req).await;
        assert_eq!(r["ok"], false, "{channel}: {}", r["data"]);
        r["error"]["code"].as_str().unwrap().to_string()
    }

    /// The bare repository behind `<owner>/<name>` on the stand-in.
    fn bare(&self, name: &str) -> PathBuf {
        let dir = self.remotes.join(format!("{name}.git"));
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "--bare", "-b", "main"]);
        dir
    }

    /// The same with one commit on main (README.md).
    fn bare_with_readme(&self, name: &str) -> PathBuf {
        let bare = self.bare(name);
        let seed = self.root.join(format!("seed-{name}"));
        self.init(&seed, "main");
        commit(&seed, "README.md");
        git(&seed, &["push", "-q", bare.to_str().unwrap(), "main"]);
        bare
    }

    fn init(&self, dir: &Path, branch: &str) {
        std::fs::create_dir_all(dir).unwrap();
        git(dir, &["init", "-q", "-b", branch]);
    }

    /// What the wizard does: the folder and the name, then the remembered sign-in.
    async fn create(&self, dir: &Path, name: &str) -> Value {
        let input = json!({ "selectionId": pick(dir, "create"), "accountId": ACCOUNT, "name": name, "owner": "standin", "visibility": "private", "localOnly": false });
        let s = self.ok("create:start", json!({ "input": input })).await;
        assert_eq!(s["phase"], "awaiting-auth", "{s}");
        self.create_step(
            &s,
            "create:authenticate",
            json!({ "credential": { "accountId": ACCOUNT, "useRemembered": true } }),
        )
        .await
    }

    async fn create_step(&self, s: &Value, channel: &str, mut req: Value) -> Value {
        req["workflowId"] = s["workflowId"].clone();
        self.ok(channel, req).await
    }

    async fn clone_start(&self, parent: &Path, folder: &str, url: &str, account: bool) -> Value {
        let to = self
            .ok(
                "clone:resolveFolder",
                json!({ "path": parent, "register": true, "create": true }),
            )
            .await;
        let input = json!({ "selectionId": to["selectionId"], "folderName": folder, "repository": url, "accountId": if account { json!(ACCOUNT) } else { Value::Null } });
        self.call("clone:start", json!({ "input": input })).await
    }

    async fn repo_list(&self) -> Vec<Value> {
        let all = self.ok("repo:list", Value::Null).await;
        all.as_array().unwrap().clone()
    }

    async fn status(&self, repo_id: &Value) -> Value {
        self.ok("git:status", json!({ "repoId": repo_id })).await
    }
}

fn pick(dir: &Path, purpose: &str) -> String {
    picks::register(dir.to_str().unwrap(), purpose)
}

fn step<'a>(s: &'a Value, id: &str) -> &'a Value {
    let steps = s["steps"].as_array().unwrap();
    steps.iter().find(|x| x["id"] == id).unwrap()
}

fn branches(dir: &Path) -> String {
    git(
        dir,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    )
}

fn head(dir: &Path, branch: &str) -> String {
    git(dir, &["rev-parse", &format!("refs/heads/{branch}")])
}

fn write(dir: &Path, file: &str, text: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(file), text).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn create_clone_and_open() {
    let started = Instant::now();
    let root = std::env::temp_dir().join("gb-repo-flows-test");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("remotes/standin")).unwrap();
    // No name and email anywhere, as on a PC where Git was just installed.
    std::fs::write(root.join(".gitconfig"), "").unwrap();
    std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    std::env::set_var("GIT_CONFIG_GLOBAL", root.join(".gitconfig"));
    std::env::set_var("GIT_TERMINAL_PROMPT", "0");
    let server = Arc::new(Server::start(
        "git-http-standin.cjs",
        &[root.join("remotes").to_str().unwrap(), "standin", TOKEN],
    ));
    let port = server.first.trim().rsplit(' ').next().unwrap();
    let base = format!("http://127.0.0.1:{port}");
    let _github = Server::start("github-standin.cjs", &[API_PORT, &base]);

    let w = |case: &str| World::new(&root, &base, case);
    // All at once, each to its end: one failure does not hide another.
    macro_rules! cases {
        ($($run:expr => $case:literal),* $(,)?) => {
            [$(($case, tokio::spawn({
                let run = $run(w($case));
                async move {
                    run.await;
                    println!("{:>6.1?}  {}", started.elapsed(), $case);
                }
            }))),*]
        };
    }
    let stop_server = server.clone();
    let cases = cases![
        create_in_an_empty_folder => "create empty",
        create_with_files => "create files",
        create_from_a_repository => "create existing",
        create_from_master => "create master",
        create_keeps_staged_files => "create staged",
        create_uses_theirs => "create use",
        create_uses_theirs_beside_files => "create use files",
        create_uses_theirs_with_commits => "create use both",
        create_uses_theirs_empty => "create use empty",
        create_publish_refused => "create refused",
        create_publish_later => "create later",
        create_locally => "create local",
        clone_with_the_account => "clone account",
        clone_an_empty_repository => "clone empty",
        clone_a_folder => "clone folder",
        clone_refusals => "clone refused",
        move |w| clone_cancelled(w, stop_server) => "clone cancel",
        open_existing => "open",
        open_what_is_no_repository => "open none",
    ];
    let mut failed = vec![];
    for (case, run) in cases {
        if run.await.is_err() {
            failed.push(case);
        }
    }
    println!("took {:?}", started.elapsed());
    assert!(failed.is_empty(), "failed (see above): {failed:?}");
    let _ = std::fs::remove_dir_all(&root);
}

// ------------------------------------------------------------------ create

/// The usual case: main is on GitHub when the wizard closes, and tracked.
async fn create_in_an_empty_folder(w: World) {
    let bare = w.bare("fresh");
    let dir = w.root.join("work/fresh");
    let s = w.create(&dir, "fresh").await;
    assert_eq!(s["phase"], "done", "{s}");
    assert_eq!(step(&s, "publish")["status"], "done", "{s}");
    assert_eq!(s["publishedBranch"], "main", "{s}");
    assert_eq!(head(&bare, "main"), head(&dir, "main"));
    let st = w.status(&s["repoId"]).await;
    assert_eq!(st["branch"], "main", "{st}");
    assert_eq!(st["upstream"], "origin/main", "{st}");
    assert_eq!(st["ahead"], 0, "{st}");
    // Made by the account: this PC has no Git name and email.
    let by = git(&dir, &["log", "-1", "--format=%an <%ae> %s"]);
    assert_eq!(
        by,
        "standin <standin@users.noreply.127.0.0.1> Initial commit"
    );
    assert_eq!(
        git(
            &dir,
            &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]
        ),
        "origin/main"
    );
    // The token is nowhere on disk or in what the window gets.
    let config = std::fs::read_to_string(dir.join(".git/config")).unwrap();
    assert!(!config.to_lowercase().contains("authorization") && !config.contains(TOKEN));
    assert!(!s.to_string().contains(TOKEN));
}

/// Files in the folder are never sent without the user seeing them: they wait in Changes.
async fn create_with_files(w: World) {
    let bare = w.bare("files");
    let dir = w.root.join("files");
    write(&dir, ".env", "SECRET=1\n");
    let s = w.create(&dir, "files").await;
    assert_eq!(s["phase"], "done", "{s}");
    assert_eq!(git(&bare, &["ls-tree", "-r", "--name-only", "main"]), "");
    let st = w.status(&s["repoId"]).await;
    assert_eq!(st["untracked"][0]["path"], ".env", "{st}");
    // The first commit then goes out with an ordinary push.
    commit(&dir, "app.txt");
    let p = w.ok("push:prepare", json!({ "repoId": s["repoId"] })).await;
    assert_eq!(p["isNewRemoteBranch"], false, "{p}");
    assert_eq!(p["commits"].as_array().unwrap().len(), 1, "{p}");
}

/// A folder that is already a repository: its main goes up as it is, not the branch being worked on.
async fn create_from_a_repository(w: World) {
    let bare = w.bare("existing");
    let dir = w.root.join("existing");
    w.init(&dir, "main");
    let first = commit(&dir, "one.txt");
    git(&dir, &["switch", "-q", "-c", "develop"]);
    commit(&dir, "two.txt");
    let s = w.create(&dir, "existing").await;
    assert_eq!(s["phase"], "done", "{s}");
    assert_eq!(branches(&bare), "main");
    assert_eq!(head(&bare, "main"), first);
    assert_eq!(git(&dir, &["branch", "--show-current"]), "develop");
}

/// A repository without a main: the branch it has is the default one.
async fn create_from_master(w: World) {
    let bare = w.bare("older");
    let dir = w.root.join("older");
    w.init(&dir, "master");
    let first = commit(&dir, "one.txt");
    let s = w.create(&dir, "older").await;
    assert_eq!(s["phase"], "done", "{s}");
    assert_eq!(s["publishedBranch"], "master", "{s}");
    assert_eq!(branches(&bare), "master");
    assert_eq!(head(&bare, "master"), first);
}

/// `git init` and `git add` were already done: what is staged stays staged.
async fn create_keeps_staged_files(w: World) {
    let bare = w.bare("staged");
    let dir = w.root.join("staged");
    w.init(&dir, "main");
    write(&dir, "plan.txt", "plan\n");
    git(&dir, &["add", "."]);
    let s = w.create(&dir, "staged").await;
    assert_eq!(s["phase"], "done", "{s}");
    assert_eq!(git(&bare, &["ls-tree", "-r", "--name-only", "main"]), "");
    let st = w.status(&s["repoId"]).await;
    assert_eq!(st["staged"][0]["path"], "plan.txt", "{st}");
}

impl World {
    /// The name exists on GitHub and the user takes that repository.
    async fn create_from_theirs(&self, dir: &Path, name: &str) -> Value {
        let s = self.create(dir, name).await;
        assert_eq!(s["phase"], "failed", "{s}");
        assert_eq!(s["fixes"][0]["id"], "use-existing", "{s}");
        let fix = json!({ "fixId": "use-existing" });
        let s = self.create_step(&s, "create:fix", fix).await;
        assert_eq!(s["phase"], "done", "{s}");
        s
    }
}

/// It has commits: they come in, nothing is sent.
async fn create_uses_theirs(w: World) {
    let bare = w.bare_with_readme("have-readme");
    let before = head(&bare, "main");
    let dir = w.root.join("have-readme");
    let s = w.create_from_theirs(&dir, "have-readme").await;
    assert_eq!(step(&s, "publish")["status"], "skipped", "{s}");
    assert_eq!(head(&bare, "main"), before);
    assert_eq!(head(&dir, "main"), before);
    assert!(dir.join("README.md").exists());
    let st = w.status(&s["repoId"]).await;
    assert_eq!(st["upstream"], "origin/main", "{st}");
    assert_eq!(st["unstaged"], json!([]), "{st}");
}

/// A file here with the same name is not overwritten: it shows as a change to GitHub's.
async fn create_uses_theirs_beside_files(w: World) {
    let bare = w.bare_with_readme("have-clash");
    let before = head(&bare, "main");
    let dir = w.root.join("have-clash");
    write(&dir, "README.md", "mine\n");
    let s = w.create_from_theirs(&dir, "have-clash").await;
    let mine = std::fs::read_to_string(dir.join("README.md")).unwrap();
    assert_eq!(mine, "mine\n");
    assert_eq!(head(&bare, "main"), before);
    assert_eq!(head(&dir, "main"), before);
    let st = w.status(&s["repoId"]).await;
    assert_eq!(st["unstaged"][0]["path"], "README.md", "{st}");
}

/// Commits on both sides: neither is touched, and the app can show how far they are apart.
async fn create_uses_theirs_with_commits(w: World) {
    let bare = w.bare_with_readme("have-both");
    let before = head(&bare, "main");
    let dir = w.root.join("have-both");
    w.init(&dir, "main");
    let mine = commit(&dir, "mine.txt");
    let s = w.create_from_theirs(&dir, "have-both").await;
    assert_eq!(head(&bare, "main"), before);
    assert_eq!(head(&dir, "main"), mine);
    let st = w.status(&s["repoId"]).await;
    assert_eq!(
        (&st["ahead"], &st["behind"]),
        (&json!(1), &json!(1)),
        "{st}"
    );
}

/// It is still empty: main is published, as for a new one.
async fn create_uses_theirs_empty(w: World) {
    let bare = w.bare("have-nothing");
    let dir = w.root.join("have-nothing");
    let s = w.create_from_theirs(&dir, "have-nothing").await;
    assert_eq!(s["publishedBranch"], "main", "{s}");
    assert_eq!(head(&bare, "main"), head(&dir, "main"));
}

/// GitHub refuses every push to this repository, until the hook is removed.
fn refuse_pushes(bare: &Path) -> PathBuf {
    let hook = bare.join("hooks/pre-receive");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let text = "#!/bin/sh\necho 'Permission to standin/x.git denied to standin.' >&2\nexit 1\n";
    std::fs::write(&hook, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    hook
}

/// The repository is there and in the list. The sign-in was not good enough: it is asked for
/// again, then the same commit goes out.
async fn create_publish_refused(w: World) {
    let bare = w.bare("refused");
    let hook = refuse_pushes(&bare);
    let dir = w.root.join("refused");
    let s = w.create(&dir, "refused").await;
    assert_eq!(s["phase"], "failed", "{s}");
    let e = &step(&s, "publish")["error"];
    assert_eq!(e["code"], "permission-denied", "{s}");
    assert_eq!(w.repo_list().await[0]["id"], s["repoId"]);
    let made = head(&dir, "main");
    std::fs::remove_file(hook).unwrap();
    let s = w.create_step(&s, "create:retry", json!({})).await;
    assert_eq!(s["phase"], "awaiting-auth", "{s}");
    let typed = json!({ "credential": { "accountId": ACCOUNT, "token": TOKEN } });
    let s = w.create_step(&s, "create:authenticate", typed).await;
    assert_eq!(s["phase"], "done", "{s}");
    assert_eq!(head(&bare, "main"), made);
}

/// The same, left for later.
async fn create_publish_later(w: World) {
    let bare = w.bare("later");
    refuse_pushes(&bare);
    let dir = w.root.join("later");
    let s = w.create(&dir, "later").await;
    assert_eq!(s["fixes"][0]["id"], "publish-later", "{s}");
    let fix = json!({ "fixId": "publish-later" });
    let s = w.create_step(&s, "create:fix", fix).await;
    assert_eq!(s["phase"], "done", "{s}");
    assert_eq!(s["publishedBranch"], Value::Null, "{s}");
    assert_eq!(step(&s, "publish")["status"], "skipped", "{s}");
    assert_eq!(branches(&bare), "");
}

/// On this computer only: nothing to publish, and no commit the user did not make.
async fn create_locally(w: World) {
    let parent = w.root.join("work");
    std::fs::create_dir_all(&parent).unwrap();
    let input = json!({ "selectionId": pick(&parent, "create"), "folderName": "notes", "accountId": null, "name": "notes", "owner": "", "visibility": "private", "localOnly": true });
    let s = w.ok("create:start", json!({ "input": input })).await;
    assert_eq!(step(&s, "publish")["status"], "skipped", "{s}");
    // It runs in the background: the window hears about it from events.
    let until = Instant::now() + Duration::from_secs(20);
    while w.repo_list().await.is_empty() {
        assert!(Instant::now() < until, "never finished");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let all = w.repo_list().await;
    assert_eq!(all[0]["name"], "notes");
    let st = w.status(&all[0]["id"]).await;
    assert_eq!(st["branch"], "main", "{st}");
    assert_eq!(branches(&parent.join("notes")), "");
}

// ------------------------------------------------------------------ clone

async fn clone_with_the_account(w: World) {
    let bare = w.bare_with_readme("have-notes");
    let url = format!("{}/standin/have-notes.git", w.git_base);
    let r = w
        .clone_start(&w.root.join("new place"), "notes", &url, true)
        .await;
    let s = &r["data"];
    let auth = json!({ "workflowId": s["workflowId"], "credential": { "accountId": ACCOUNT, "useRemembered": true } });
    let s = w.ok("clone:authenticate", auth).await;
    assert_eq!(s["phase"], "done", "{s}");
    let dir = w.root.join("new place/notes");
    assert_eq!(head(&dir, "main"), head(&bare, "main"));
    assert_eq!(git(&dir, &["remote", "get-url", "origin"]), url);
    let st = w.status(&s["repo"]["id"]).await;
    assert_eq!(st["upstream"], "origin/main", "{st}");
    let all = w.repo_list().await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["account"]["id"], ACCOUNT, "{}", all[0]);
}

/// A repository without commits clones too, ready for its first one.
async fn clone_an_empty_repository(w: World) {
    w.bare("have-empty");
    let url = format!("{}/standin/have-empty.git", w.git_base);
    let r = w.clone_start(&w.root, "blank", &url, true).await;
    let auth = json!({ "workflowId": r["data"]["workflowId"], "credential": { "accountId": ACCOUNT, "useRemembered": true } });
    let s = w.ok("clone:authenticate", auth).await;
    assert_eq!(s["phase"], "done", "{s}");
    let st = w.status(&s["repo"]["id"]).await;
    assert_eq!(st["branch"], "main", "{st}");
}

/// From a folder on this computer, without a sign-in.
async fn clone_a_folder(w: World) {
    let src = w.root.join("my source");
    w.init(&src, "main");
    let tip = commit(&src, "one.txt");
    let r = w
        .clone_start(&w.root, "copy", src.to_str().unwrap(), false)
        .await;
    let auth = json!({ "workflowId": r["data"]["workflowId"], "auth": { "method": "none" } });
    let s = w.ok("clone:authenticate", auth).await;
    assert_eq!(s["phase"], "done", "{s}");
    assert_eq!(head(&w.root.join("copy"), "main"), tip);
}

async fn clone_refusals(w: World) {
    let url = format!("{}/standin/have-private.git", w.git_base);
    let bare = w.bare_with_readme("have-private");
    // Something is already in that place.
    std::fs::create_dir_all(w.root.join("taken")).unwrap();
    let r = w.clone_start(&w.root, "taken", &url, true).await;
    assert_eq!(r["error"]["code"], "already-exists", "{r}");
    let r = w.clone_start(&w.root, "x", "not a repository", true).await;
    assert_eq!(r["error"]["code"], "invalid-url", "{r}");
    // A repository the account cannot see stops before anything is downloaded.
    let gone = format!("{}/standin/gone.git", w.git_base);
    let r = w.clone_start(&w.root, "gone", &gone, true).await;
    let auth = json!({ "workflowId": r["data"]["workflowId"], "credential": { "accountId": ACCOUNT, "useRemembered": true } });
    let s = w.ok("clone:authenticate", auth).await;
    assert_eq!(
        step(&s, "verify-access")["error"]["code"],
        "repo-not-found",
        "{s}"
    );
    assert!(!w.root.join("gone").exists());
    // A wrong token can be corrected in the same window.
    let r = w.clone_start(&w.root, "private", &url, true).await;
    let id = &r["data"]["workflowId"];
    let with =
        |t: &str| json!({ "workflowId": id, "credential": { "accountId": ACCOUNT, "token": t } });
    let s = w.ok("clone:authenticate", with("wrong")).await;
    assert_eq!(s["phase"], "awaiting-auth", "{s}");
    let s = w.ok("clone:authenticate", with(TOKEN)).await;
    assert_eq!(s["phase"], "done", "{s}");
    assert_eq!(head(&w.root.join("private"), "main"), head(&bare, "main"));
}

/// Cancel stops Git itself, and the partial folder can be removed.
async fn clone_cancelled(w: World, server: Arc<Server>) {
    w.bare_with_readme("have-stuck");
    let url = format!("{}/standin/have-stuck.git", w.git_base);
    let r = w.clone_start(&w.root, "stuck", &url, true).await;
    let id = r["data"]["workflowId"].clone();
    let auth =
        json!({ "workflowId": id, "credential": { "accountId": ACCOUNT, "useRemembered": true } });
    let stop = async {
        let asked = "ok POST /standin/have-stuck.git/git-upload-pack";
        server.wait_for(asked, Duration::from_secs(20)).await;
        w.ok("clone:cancel", json!({ "workflowId": id })).await;
    };
    let (s, ()) = tokio::join!(w.ok("clone:authenticate", auth), stop);
    assert_eq!(s["phase"], "cancelled", "{s}");
    let gone = "gone POST /standin/have-stuck.git/git-upload-pack";
    server.wait_for(gone, Duration::from_secs(10)).await;
    let dir = w.root.join("stuck");
    if dir.exists() {
        assert_eq!(s["leftoverFolder"], json!(dir), "{s}");
        let s = w
            .ok(
                "clone:removeLeftover",
                json!({ "workflowId": id, "confirmed": true }),
            )
            .await;
        assert_eq!(s["leftoverFolder"], Value::Null, "{s}");
        assert!(!dir.exists(), "the partial folder is still there");
    }
    assert!(w.repo_list().await.is_empty());
}

// ------------------------------------------------------------------ open existing

async fn open_existing(w: World) {
    let open = |dir: PathBuf| {
        let id = pick(&dir, "open");
        w.ok("repo:addExisting", json!({ "selectionId": id }))
    };
    let dir = w.root.join("my project");
    w.init(&dir, "main");
    write(&dir.join("src/deep"), "a.txt", "a\n");
    commit(&dir, "one.txt");
    let r = open(dir.clone()).await;
    assert_eq!(r["name"], "my project", "{r}");
    assert_eq!(r["exists"], true, "{r}");
    // A folder inside it, and the same folder again, are the same repository.
    let inside = open(dir.join("src/deep")).await;
    assert_eq!(inside["id"], r["id"], "{inside}");
    assert_eq!(open(dir.clone()).await["id"], r["id"]);
    assert_eq!(w.repo_list().await.len(), 1);
    // Without commits, and a worktree of the first.
    let blank = w.root.join("blank");
    w.init(&blank, "trunk");
    let b = open(blank).await;
    assert_eq!(w.status(&b["id"]).await["branch"], "trunk");
    let tree = w.root.join("tree");
    git(&dir, &["worktree", "add", "-q", tree.to_str().unwrap()]);
    let t = open(tree).await;
    assert_eq!(w.status(&t["id"]).await["branch"], "tree");
}

async fn open_what_is_no_repository(w: World) {
    let plain = w.root.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let dir = w.root.join("project");
    w.init(&dir, "main");
    let bare = w.root.join("bare.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "-q", "--bare"]);
    for (dir, code) in [
        (plain, "not-a-repo"),
        (bare, "bare-repo"),
        (dir.join(".git"), "bare-repo"),
    ] {
        let id = pick(&dir, "open");
        let e = w
            .error("repo:addExisting", json!({ "selectionId": id }))
            .await;
        assert_eq!(e, code, "{}", dir.display());
    }
    assert!(w.repo_list().await.is_empty());
}
