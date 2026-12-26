//! Push, fetch, pull, clone and pull requests with a real sign-in, against servers that check it.
//! v4.0.2 failed here ("Background Service Unavailable"): only the old Node sidecar could resolve a
//! sign-in, and nothing tested the app without it.
//!
//! Git talks to `git http-backend` behind HTTP Basic auth (scripts/git-http-standin.cjs), GitHub's
//! API is the gate's stand-in (scripts/github-standin.cjs), and SSH is a stub that checks the key.

use git_baba_lib::ported::common::Repo;
use git_baba_lib::ported::{auth, dispatch, Env};
use serde_json::{json, Value};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

const TOKEN: &str = "gbfix_standin_token_0001";
/// The same account's other sign-in, kept by Git: it may change workflow files.
const GIT_TOKEN: &str = "gbfix_standin_token_0002";
const API: &str = "https://127.0.0.1:47321/api/v3";

fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("scripts")
        .join(name)
}

fn fixture(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(script(name)).unwrap()).unwrap()
}

/// A Node helper that prints "… listening …" once it is ready; stopped at the end of the test.
struct Server {
    child: Child,
    first: String,
    log: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start(name: &str, args: &[&str]) -> Self {
        let mut child = Command::new("node")
            .arg(script(name))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start node");
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut first = String::new();
        out.read_line(&mut first).unwrap();
        assert!(first.contains("listening"), "{name}: {first}");
        let log = Arc::new(Mutex::new(vec![]));
        let sink = log.clone();
        std::thread::spawn(move || {
            for l in out.lines().map_while(Result::ok) {
                sink.lock().unwrap().push(l);
            }
        });
        Server { child, first, log }
    }

    fn take_log(&self) -> Vec<String> {
        // The lines come through a pipe: let the last ones arrive.
        std::thread::sleep(std::time::Duration::from_millis(150));
        std::mem::take(&mut self.log.lock().unwrap())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // The whole tree: `node` may be a launcher (a version manager's shim) with node under it.
        #[cfg(windows)]
        let _ = Command::new("taskkill")
            .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str) -> String {
    std::fs::write(dir.join(file), format!("{file}\n")).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", &format!("Add {file}")]);
    git(dir, &["rev-parse", "HEAD"])
}

struct World {
    root: PathBuf,
    env: Env,
    repos: Vec<Value>,
}

impl World {
    fn new(root: PathBuf) -> Self {
        let _ = std::fs::remove_dir_all(&root);
        for d in ["userData/secrets-tauri/accounts", "home/.ssh", "remotes"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let key = {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode([7u8; 32])
        };
        let tls = fixture("fixture-github-tls.json");
        let env = Env {
            version: "0.0.0".into(),
            encryption_available: true,
            user_data: root.join("userData"),
            op_log: None,
            home: Some(root.join("home")),
            secrets_key: Some(key),
            github_ca: Some(tls["ca"].as_str().unwrap().into()),
            host: None,
            dev_menus: false,
        };
        let w = World {
            root,
            env,
            repos: vec![],
        };
        w.account(true);
        w
    }

    /// The one account, signed in (its token saved) or not.
    fn account(&self, signed_in: bool) {
        let a = json!({ "id": "acctStand001", "login": "standin", "name": null, "orgs": [], "apiBaseUrl": API, "addedAt": "2026-01-01T00:00:00.000Z", "lastVerifiedAt": "2026-01-01T00:00:00.000Z", "method": "token" });
        let d = json!({ "version": 1, "activeAccountId": "acctStand001", "accounts": [a], "signedOut": [] });
        std::fs::write(self.env.user_data.join("accounts.json"), d.to_string()).unwrap();
        let file = self
            .env
            .user_data
            .join("secrets-tauri/accounts/acctStand001.bin");
        let _ = std::fs::remove_file(&file);
        if signed_in {
            let key = self.env.secrets_key.as_deref().unwrap();
            std::fs::write(file, git_baba_lib::secrets::encrypt(key, TOKEN).unwrap()).unwrap();
        }
    }

    /// A repository with one pushed and one unpushed commit, whose remote is then set to `url`.
    fn repo(&mut self, id: &str, url: &str, settings: Value) -> PathBuf {
        let bare = self.root.join("remotes/acme").join(format!("{id}.git"));
        std::fs::create_dir_all(&bare).unwrap();
        git(&bare, &["init", "-q", "--bare", "-b", "main"]);
        let dir = self.root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        commit(&dir, "one.txt");
        git(&dir, &["remote", "add", "origin", bare.to_str().unwrap()]);
        git(&dir, &["push", "-q", "-u", "origin", "main"]);
        git(&dir, &["remote", "set-url", "origin", url]);
        commit(&dir, "two.txt");
        let mut s = json!({ "runHooks": false, "allowSystemCredentials": false, "allowSavedCredentials": false });
        for (k, v) in settings.as_object().unwrap() {
            s[k] = v.clone();
        }
        self.repos
            .push(json!({ "id": id, "name": id, "path": dir, "addedAt": "", "settings": s }));
        let d = json!({ "version": 1, "repos": self.repos });
        std::fs::write(self.env.user_data.join("repositories.json"), d.to_string()).unwrap();
        dir
    }

    fn remote_head(&self, id: &str) -> String {
        let bare = self.root.join("remotes/acme").join(format!("{id}.git"));
        git(&bare, &["rev-parse", "main"])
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

    /// What the Push button does (PushDialog.tsx).
    async fn push(&self, id: &str, auth: Value) -> Value {
        let p = self.ok("push:prepare", json!({ "repoId": id })).await;
        let req = json!({ "repoId": id, "confirmationId": p["confirmationId"], "auth": auth });
        self.call("push:execute", req).await
    }
}

fn configured() -> Value {
    json!({ "method": "configured" })
}

#[tokio::test(flavor = "multi_thread")]
async fn signs_in_for_real() {
    // Only this test's own Git settings and credentials, never the user's.
    let root = std::env::temp_dir().join("gb-sign-in-test");
    std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    std::env::set_var("GIT_CONFIG_GLOBAL", root.join("home/.gitconfig"));
    std::env::set_var("GIT_TERMINAL_PROMPT", "0");
    let mut w = World::new(root.clone());
    std::fs::write(
        root.join("home/.gitconfig"),
        format!("[user]\n\tname = T\n\temail = t@example.com\n[credential]\n\thelper = \"!f() {{ echo username=standin; echo password={GIT_TOKEN}; }}; f\"\n"),
    )
    .unwrap();
    let _github = Server::start("github-standin.cjs", &[]);
    let remotes = root.join("remotes");
    let server = Server::start(
        "git-http-standin.cjs",
        &[
            remotes.to_str().unwrap(),
            "x-access-token",
            TOKEN,
            GIT_TOKEN,
            "ghs_standin_install_0001",
            "ghs_standin_workflow_0001",
        ],
    );
    let port = server.first.trim().rsplit(' ').next().unwrap().to_string();

    account_push_fetch_pull(&mut w, &server, &port).await;
    account_token_stays_on_its_server(&mut w, &server, &port).await;
    signed_out_account(&mut w, &server, &port).await;
    typed_token(&mut w, &port).await;
    clone_with_token(&w, &port).await;
    workflow_files(&mut w, &port).await;
    workflow_files_as_app(&mut w, &port).await;
    automatic_account(&mut w, &port).await;
    ssh_key(&mut w).await;
    automatic_ssh(&mut w).await;
    github_app(&mut w).await;
    incomplete_settings(&w).await;
    let _ = std::fs::remove_dir_all(&root);
}

/// "Sign in as: account" (Security & Access): the user's case.
async fn account_push_fetch_pull(w: &mut World, server: &Server, port: &str) {
    let url = format!("http://127.0.0.1:{port}/acme/accountRepo.git");
    let sign_in = json!({ "signIn": { "commit": "account", "others": "account" } });
    let dir = w.repo("accountRepo", &url, sign_in);

    let r = w.push("accountRepo", configured()).await;
    assert_eq!(r["ok"], true, "push: {}", r["error"]);
    assert_eq!(
        r["data"]["authDescription"],
        "GitHub account standin (signed in)"
    );
    assert_eq!(
        w.remote_head("accountRepo"),
        git(&dir, &["rev-parse", "HEAD"])
    );
    let log = server.take_log();
    assert!(
        log.iter()
            .any(|l| l == "ok POST /acme/accountRepo.git/git-receive-pack"),
        "{log:?}"
    );
    assert!(
        !r.to_string().contains(TOKEN),
        "the token must not be shown"
    );

    // Someone else pushes; fetch sees it, pull brings it in.
    let other = w.root.join("other");
    let bare = w.root.join("remotes/acme/accountRepo.git");
    git(
        &w.root,
        &[
            "clone",
            "-q",
            bare.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    let theirs = commit(&other, "three.txt");
    git(&other, &["push", "-q"]);
    w.ok(
        "git:fetch",
        json!({ "repoId": "accountRepo", "auth": configured() }),
    )
    .await;
    assert_eq!(git(&dir, &["rev-parse", "origin/main"]), theirs);
    let p = w
        .ok(
            "pull:prepare",
            json!({ "repoId": "accountRepo", "auth": configured() }),
        )
        .await;
    w.ok(
        "pull:execute",
        json!({ "repoId": "accountRepo", "reviewId": p["reviewId"], "strategy": "ff-only", "acknowledgedRisk": false }),
    )
    .await;
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), theirs);
    // Nothing was written to the repository's settings on disk.
    let config = std::fs::read_to_string(dir.join(".git/config")).unwrap();
    assert!(!config.to_lowercase().contains("authorization"));
}

/// The account's token is not sent to a remote on another server.
async fn account_token_stays_on_its_server(w: &mut World, server: &Server, port: &str) {
    let url = format!("http://localhost:{port}/acme/elsewhere.git");
    w.repo(
        "elsewhere",
        &url,
        json!({ "signIn": { "others": "account" } }),
    );
    server.take_log();
    let r = w.push("elsewhere", configured()).await;
    assert_eq!(r["error"]["code"], "repo-mismatch", "{r}");
    assert_eq!(server.take_log(), Vec::<String>::new());
}

async fn signed_out_account(w: &mut World, server: &Server, port: &str) {
    let url = format!("http://127.0.0.1:{port}/acme/signedout.git");
    w.repo(
        "signedout",
        &url,
        json!({ "signIn": { "others": "account" } }),
    );
    w.account(false);
    server.take_log();
    let r = w.push("signedout", configured()).await;
    assert_eq!(r["error"]["code"], "session-required", "{r}");
    assert_eq!(server.take_log(), Vec::<String>::new());
    w.account(true);
}

async fn typed_token(w: &mut World, port: &str) {
    let url = format!("http://127.0.0.1:{port}/acme/typedRepo.git");
    let dir = w.repo("typedRepo", &url, json!({ "allowSavedCredentials": true }));
    let auth = |token: &str| json!({ "method": "pat", "username": "x-access-token", "token": token, "saveForRepo": true });
    let r = w.push("typedRepo", auth("wrong-token")).await;
    assert_eq!(r["ok"], false, "a wrong token must be refused");
    assert_ne!(r["error"]["code"], "bridge");
    let r = w.push("typedRepo", auth(TOKEN)).await;
    assert_eq!(r["ok"], true, "push: {}", r["error"]);
    assert_eq!(
        w.remote_head("typedRepo"),
        git(&dir, &["rev-parse", "HEAD"])
    );
    // The token was kept, encrypted, for next time.
    let saved = std::fs::read(w.env.user_data.join("secrets-tauri/typedRepo.bin")).unwrap();
    assert!(!String::from_utf8_lossy(&saved).contains(TOKEN));
    commit(&dir, "three.txt");
    let r = w
        .push("typedRepo", json!({ "method": "pat", "useSaved": true }))
        .await;
    assert_eq!(r["ok"], true, "push: {}", r["error"]);
    assert_eq!(
        w.remote_head("typedRepo"),
        git(&dir, &["rev-parse", "HEAD"])
    );
}

async fn clone_with_token(w: &World, port: &str) {
    let parent = w.root.join("clones");
    std::fs::create_dir_all(&parent).unwrap();
    let f = w
        .ok(
            "clone:resolveFolder",
            json!({ "path": parent, "register": true }),
        )
        .await;
    let input = json!({ "selectionId": f["selectionId"], "folderName": "typed-copy", "repository": format!("http://127.0.0.1:{port}/acme/typedRepo.git") });
    let s = w.ok("clone:start", json!({ "input": input })).await;
    let auth = json!({ "method": "pat", "username": "x-access-token", "token": TOKEN });
    let s = w
        .ok(
            "clone:authenticate",
            json!({ "workflowId": s["workflowId"], "auth": auth }),
        )
        .await;
    assert_eq!(s["phase"], "done", "{s}");
    assert_eq!(
        git(&parent.join("typed-copy"), &["rev-parse", "HEAD"]),
        w.remote_head("typedRepo")
    );
}

/// GitHub refuses a push that changes a workflow file when the sign-in may not: it goes again with
/// the account's sign-in that may, and is explained when there is none.
async fn workflow_files(w: &mut World, port: &str) {
    let refuse = |w: &World, id: &str, unless: &str| {
        refuse_workflows(
            &w.root.join(format!("remotes/acme/{id}.git")),
            unless,
            "an OAuth App",
            "`workflow` scope",
        );
    };
    let sign_in = json!({ "signIn": { "commit": "account", "others": "account" } });
    let url = |id: &str| format!("http://127.0.0.1:{port}/acme/{id}.git");

    let dir = w.repo("workflowRepo", &url("workflowRepo"), sign_in.clone());
    refuse(w, "workflowRepo", "other");
    let r = w.push("workflowRepo", configured()).await;
    assert_eq!(r["ok"], true, "push: {}", r["error"]);
    let how = &r["data"]["authDescription"];
    assert_eq!(how, "GitHub account standin (Git's saved sign-in)");
    assert_eq!(
        w.remote_head("workflowRepo"),
        git(&dir, &["rev-parse", "HEAD"])
    );
    assert!(!r.to_string().contains(GIT_TOKEN));

    let dir = w.repo("refusedRepo", &url("refusedRepo"), sign_in);
    refuse(w, "refusedRepo", "nobody");
    let r = w.push("refusedRepo", configured()).await;
    assert_eq!(r["error"]["code"], "workflow-permission", "{r}");
    assert_ne!(
        w.remote_head("refusedRepo"),
        git(&dir, &["rev-parse", "HEAD"])
    );
    let history = std::fs::read_to_string(w.env.user_data.join("history.json")).unwrap();
    assert!(!history.contains(TOKEN) && !history.contains(GIT_TOKEN));
}

/// GitHub's own refusal, for every sign-in but `unless` (GB_TOKEN, scripts/git-http-standin.cjs).
fn refuse_workflows(bare: &Path, unless: &str, who: &str, what: &str) {
    let hook = bare.join("hooks/pre-receive");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(
        &hook,
        format!("#!/bin/sh\n[ \"$GB_TOKEN\" = {unless} ] && exit 0\necho 'refusing to allow {who} to create or update workflow `.github/workflows/release.yml` without {what}' >&2\nexit 1\n"),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// The same with a GitHub App: explained while the App has no "Workflows" permission, and pushed once
/// it was given. No token stays behind.
async fn workflow_files_as_app(w: &mut World, port: &str) {
    let app = fixture("fixture-github-app.json");
    let pem = w.root.join("home/workflows.pem");
    std::fs::write(&pem, app["privateKey"].as_str().unwrap()).unwrap();
    let app_id = app["appId"].to_string();
    let settings = json!({
        "apiBaseUrl": API,
        "signIn": { "commit": "account", "others": "app", "appId": app_id, "appKeyPath": pem },
        "githubApp": { "appId": app_id, "owner": "standco", "repo": "widgets" },
    });
    // An App is only used on github.com: Git reaches the local server under that name.
    let dir = w.repo(
        "appWorkflows",
        "https://github.com/standco/widgets.git",
        settings,
    );
    let proxy = format!("http://127.0.0.1:{port}");
    git(&dir, &["config", "http.https://github.com/.proxy", &proxy]);
    git(
        &dir,
        &["config", "http.https://github.com/.sslVerify", "false"],
    );
    let bare = w.root.join("remotes/standco/widgets.git");
    std::fs::create_dir_all(bare.parent().unwrap()).unwrap();
    std::fs::rename(w.root.join("remotes/acme/appWorkflows.git"), &bare).unwrap();
    refuse_workflows(
        &bare,
        "app-workflows",
        "a GitHub App",
        "`workflows` permission",
    );
    let head = git(&dir, &["rev-parse", "HEAD"]);
    let tokens = |list: Value| -> Vec<Value> {
        let all = list.as_array().unwrap();
        all.iter().map(|t| t["status"].clone()).collect()
    };

    let r = w.push("appWorkflows", configured()).await;
    assert_eq!(r["error"]["code"], "workflow-permission", "{r}");
    assert_ne!(git(&bare, &["rev-parse", "main"]), head);
    assert_eq!(
        tokens(w.ok("github:tokenList", Value::Null).await),
        ["revoked"]
    );
    // The app still opens it as a GitHub App: the person chose that.
    assert_eq!(w.open("appWorkflows").await["signIn"]["others"], "app");

    let r = w.push("appWorkflows", configured()).await;
    assert_eq!(r["ok"], true, "push: {}", r["error"]);
    assert_eq!(git(&bare, &["rev-parse", "main"]), head);
    assert_eq!(r["data"]["tokenRevoked"], true, "{r}");
    // The ordinary token (the stand-in gives the same one each time) and the wider one.
    let list = tokens(w.ok("github:tokenList", Value::Null).await);
    assert_eq!(list, ["revoked", "revoked"]);
    assert!(!r.to_string().contains("ghs_standin"));
    w.ok("github:tokenClearFinished", Value::Null).await;
}

impl World {
    /// Opening the repository in the app: one step after the other, as RepoView does.
    async fn open(&self, id: &str) -> Value {
        for _ in 0..3 {
            let r = self.ok("repo:autoSignIn", json!({ "repoId": id })).await;
            if r["more"] == false {
                return self.settings(id);
            }
        }
        panic!("{id}: never done");
    }

    fn settings(&self, id: &str) -> Value {
        let text = std::fs::read_to_string(self.env.user_data.join("repositories.json")).unwrap();
        let all: Value = serde_json::from_str(&text).unwrap();
        let repos = all["repos"].as_array().unwrap();
        repos.iter().find(|r| r["id"] == id).unwrap()["settings"].clone()
    }
}

/// Nobody chose a sign-in and there is no SSH key: the account, never a GitHub App.
async fn automatic_account(w: &mut World, port: &str) {
    let account = json!({ "commit": "account", "others": "account", "auto": true });
    w.repo(
        "autoRepo",
        "https://github.com/acme/autoRepo.git",
        json!({ "githubApp": { "appId": "1", "owner": "acme", "repo": "autoRepo" } }),
    );
    assert_eq!(w.open("autoRepo").await["signIn"], account);
    // An action that comes first sets it too, instead of being refused.
    w.repo(
        "earlyRepo",
        "https://github.com/acme/earlyRepo.git",
        json!({}),
    );
    let repo = Repo {
        id: "earlyRepo".into(),
        name: Some("early".into()),
        path: String::new(),
        run_hooks: false,
        settings: json!({}),
    };
    let e = auth::resolve(
        &w.env,
        &repo,
        "https://github.com/acme/earlyRepo.git",
        &configured(),
        "configured",
        "push",
        false,
    )
    .await
    .err()
    .expect("the test's account is on another server");
    assert_eq!(e.code, "repo-mismatch");
    assert_eq!(w.settings("earlyRepo")["signIn"], account);

    // What a person chose stays, also when it does not work.
    for (id, signin) in [
        (
            "chosenApp",
            json!({ "commit": "account", "others": "app", "appId": "1", "appKeyPath": "C:/x.pem" }),
        ),
        ("chosenSsh", json!({ "commit": "account", "others": "ssh" })),
        (
            "chosenAccount",
            json!({ "commit": "account", "others": "account" }),
        ),
    ] {
        w.repo(
            id,
            "https://github.com/acme/x.git",
            json!({ "signIn": signin }),
        );
        assert_eq!(w.open(id).await["signIn"], signin);
    }

    // A server the app does not know is never shown a key, and has no account.
    let url = format!("http://127.0.0.1:{port}/acme/otherServer.git");
    w.repo("otherServer", &url, json!({}));
    assert_eq!(w.open("otherServer").await["signIn"], Value::Null);
}

/// An SSH key of this PC that can read the repository is chosen, and the remote stays as it is.
async fn automatic_ssh(w: &mut World) {
    let key = w.root.join("home/.ssh/id_test");
    let on_file = |s: &Value| {
        let p = s["sshKeyPath"].as_str().unwrap_or("").replace('\\', "/");
        p.ends_with("/.ssh/id_test")
    };
    let ssh = json!({ "commit": "account", "others": "ssh", "auto": true });
    let known = "git@gitlab.com:acme/autoSshKey.git";
    let dir = w.repo("autoSshKey", known, json!({}));
    let s = w.open("autoSshKey").await;
    assert_eq!(s["signIn"], ssh, "{s}");
    assert!(on_file(&s), "{s}");
    assert_eq!(git(&dir, &["remote", "get-url", "origin"]), known);
    let r = w.push("autoSshKey", configured()).await;
    assert_eq!(r["ok"], true, "push: {}", r["error"]);

    // A GitHub repository starts with the account and moves to the key.
    w.repo(
        "autoHubKey",
        "https://github.com/acme/autoHubKey.git",
        json!({ "signIn": { "commit": "account", "others": "account", "auto": true } }),
    );
    assert_eq!(w.open("autoHubKey").await["signIn"], ssh);
    // A repository the key cannot read keeps the account.
    w.repo(
        "autoNoAccess",
        "https://github.com/acme/gone.git",
        json!({}),
    );
    assert_eq!(w.open("autoNoAccess").await["signIn"]["others"], "account");
    // A server only the repository names is not shown the key.
    w.repo(
        "autoStrange",
        "git@git.example.test:acme/autoStrange.git",
        json!({}),
    );
    assert_eq!(w.open("autoStrange").await["signIn"], Value::Null);

    // The key is gone: the next opening goes back to the account, and to nothing elsewhere.
    let away = w.root.join("home/id_test");
    std::fs::rename(&key, &away).unwrap();
    let s = w.open("autoHubKey").await;
    assert_eq!(s["signIn"]["others"], "account", "{s}");
    assert_eq!(w.open("autoSshKey").await["signIn"], Value::Null);
    // Gone while the repository is open: the action itself chooses again (and gets as far as the
    // account, which in this test is on another server).
    w.repo(
        "autoGone",
        "https://github.com/acme/autoGone.git",
        json!({ "signIn": ssh, "sshKeyPath": key }),
    );
    let r = w.push("autoGone", configured()).await;
    assert_eq!(r["error"]["code"], "repo-mismatch", "{r}");
    assert_eq!(w.settings("autoGone")["signIn"]["others"], "account");
    std::fs::rename(&away, &key).unwrap();
}

/// "Sign in as: SSH key": git runs ssh with exactly the chosen key.
async fn ssh_key(w: &mut World) {
    let bin = w.root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let ssh = bin.join("ssh");
    // Accepts only "-i …/id_test", then runs the command on the local bare repositories.
    std::fs::write(
        &ssh,
        "#!/bin/sh\ncase \"$*\" in *\"-i \"*\"/id_test -o IdentitiesOnly=yes\"*) ;; *) echo \"no key: $*\" >&2; exit 255 ;; esac\nfor last; do :; done\ncd \"$GB_TEST_REMOTES\" && eval \"$last\"\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let old = std::env::var_os("PATH").unwrap();
    let paths = std::iter::once(bin).chain(std::env::split_paths(&old));
    std::env::set_var("PATH", std::env::join_paths(paths).unwrap());
    std::env::set_var("GB_TEST_REMOTES", w.root.join("remotes"));

    let key = w.root.join("home/.ssh/id_test");
    let keygen = |file: &Path, pass: &str| {
        let ok = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-C", "test", "-N", pass, "-f"])
            .arg(file)
            .status()
            .unwrap();
        assert!(ok.success());
    };
    keygen(&key, "");
    let settings = json!({ "signIn": { "others": "ssh" }, "sshKeyPath": key });
    let dir = w.repo(
        "oversshRepo",
        "git@git.example.test:acme/oversshRepo.git",
        settings,
    );
    let r = w.push("oversshRepo", configured()).await;
    assert_eq!(r["ok"], true, "push: {}", r["error"]);
    let how = r["data"]["authDescription"].as_str().unwrap();
    assert!(how.starts_with("SSH key id_test (SHA256:"), "{how}");
    assert_eq!(
        w.remote_head("oversshRepo"),
        git(&dir, &["rev-parse", "HEAD"])
    );

    // A protected key: the passphrase is checked first, and never part of the command.
    let locked = w.root.join("home/.ssh/id_locked");
    keygen(&locked, "right one");
    let repo = Repo {
        id: "oversshRepo".into(),
        name: Some("overssh".into()),
        path: String::new(),
        run_hooks: false,
        settings: json!({ "sshKeyPath": locked }),
    };
    for (pass, code) in [(None, "auth-input"), (Some("wrong"), "ssh-passphrase")] {
        let a = json!({ "method": "ssh", "keySource": "file", "keyHandle": "saved", "passphrase": pass });
        let e = auth::resolve(
            &w.env,
            &repo,
            "git@git.example.test:a/b.git",
            &a,
            "ssh",
            "push",
            false,
        )
        .await
        .err()
        .expect("refused");
        assert_eq!(e.code, code);
    }
    let a = json!({ "method": "ssh", "keySource": "file", "keyHandle": "saved", "passphrase": "right one" });
    let r = auth::resolve(
        &w.env,
        &repo,
        "git@git.example.test:a/b.git",
        &a,
        "ssh",
        "push",
        false,
    )
    .await
    .unwrap_or_else(|e| panic!("{}", e.message));
    let get = |k: &str| r.env.iter().find(|x| x.0 == k).map(|x| x.1.clone());
    assert_eq!(get("GG_SSH_PASSPHRASE").as_deref(), Some("right one"));
    assert!(!get("GIT_SSH_COMMAND").unwrap().contains("right one"));
    assert_eq!(r.secrets, ["right one"]);
}

/// "Sign in as: GitHub App": a token for this repository only, revoked afterwards.
async fn github_app(w: &mut World) {
    let app = fixture("fixture-github-app.json");
    let pem = w.root.join("home/app.pem");
    std::fs::write(&pem, app["privateKey"].as_str().unwrap()).unwrap();
    let app_id = app["appId"].to_string();
    let settings = json!({
        "apiBaseUrl": API,
        "signIn": { "others": "app", "appId": app_id, "appKeyPath": pem },
        "githubApp": { "appId": app_id, "owner": "standco", "repo": "widgets", "registryId": "appFixture01" },
    });
    w.repo(
        "viaAppRepo",
        "git@github.com:standco/widgets.git",
        settings.clone(),
    );
    let repo = Repo {
        id: "viaAppRepo".into(),
        name: Some("viaapp".into()),
        path: String::new(),
        run_hooks: false,
        settings,
    };
    let url = "git@github.com:standco/widgets.git";
    let mut r = auth::resolve(
        &w.env,
        &repo,
        url,
        &configured(),
        "configured",
        "push",
        false,
    )
    .await
    .unwrap_or_else(|e| panic!("{}: {}", e.code, e.message));
    assert_eq!(
        r.transport_url.as_deref(),
        Some("https://github.com/standco/widgets.git")
    );
    assert!(r.env.contains(&(
        "GIT_CONFIG_KEY_1".to_string(),
        "http.https://github.com/.extraHeader".to_string()
    )));
    assert!(!r.description.contains(&r.secrets[0]), "{}", r.description);
    let list = w.ok("github:tokenList", Value::Null).await;
    assert_eq!(list[0]["status"], "active", "{list}");
    assert_eq!(auth::cleanup(&w.env, &mut r).await, Some(true));
    assert_eq!(auth::cleanup(&w.env, &mut r).await, None, "revoked once");
    let list = w.ok("github:tokenList", Value::Null).await;
    assert_eq!(list[0]["status"], "revoked", "{list}");
    let history = std::fs::read_to_string(w.env.user_data.join("history.json")).unwrap();
    assert!(history.contains("Token used for push revoked on GitHub"));
    // The installation found on the way is remembered, next to what was already known.
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(w.env.user_data.join("repositories.json")).unwrap(),
    )
    .unwrap();
    let mine = saved["repos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "viaAppRepo")
        .unwrap();
    let g = &mine["settings"]["githubApp"];
    assert_eq!(g["installationId"], app["installationId"].to_string());
    assert_eq!(g["registryId"], "appFixture01");

    // An App may only be used for the repository the remote points to.
    let other = "https://github.com/standco/other.git";
    let a = json!({ "method": "github-app", "appId": app_id, "owner": "standco", "repo": "widgets", "privateKey": app["privateKey"] });
    let e = auth::resolve(&w.env, &repo, other, &a, "github-app", "push", false)
        .await
        .err()
        .expect("refused");
    assert_eq!(e.code, "repo-mismatch");
}

/// What Security & Access lacks is said, instead of "Background Service Unavailable".
async fn incomplete_settings(w: &World) {
    let cases = [
        (json!({}), "auth-required"),
        (json!({ "signIn": { "others": "ssh" } }), "auth-required"),
        (json!({ "signIn": { "others": "app" } }), "auth-required"),
        (
            json!({ "signIn": { "others": "app", "appId": "1", "appKeyPath": "C:/nowhere/x.pem" } }),
            "invalid-private-key",
        ),
        (
            json!({ "signIn": { "others": "ssh" }, "sshKeyPath": "C:/nowhere/id" }),
            "ssh-key-missing",
        ),
    ];
    for (settings, code) in cases {
        let repo = Repo {
            id: "incomplete".into(),
            name: Some("demo".into()),
            path: String::new(),
            run_hooks: false,
            settings: settings.clone(),
        };
        let url = "https://github.com/acme/demo.git";
        let e = auth::resolve(
            &w.env,
            &repo,
            url,
            &configured(),
            "configured",
            "push",
            false,
        )
        .await
        .err()
        .expect("refused");
        assert_eq!(e.code, code, "{settings}: {}", e.message);
    }
}
