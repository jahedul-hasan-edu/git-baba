//! Discarding, editing, deleting and resolving files never lose what Git cannot bring back. In v1.1.1
//! discard went on without its backup, saving a file or a resolved conflict that is not UTF-8 replaced its
//! accented letters, and a deleted file that was never committed was gone for good. Up to v1.1.2 saving a
//! file wrote over what another program had changed in it meanwhile.

mod support;

use git_baba_lib::ported::{dispatch, Env};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use support::{commit, git};

const REPO: &str = "fileSafety01";

struct World {
    root: PathBuf,
    dir: PathBuf,
    env: Env,
}

impl World {
    /// A repository with one commit (one.txt), and app data of its own.
    fn new(case: &str) -> Self {
        let root = std::env::temp_dir().join(format!("gb-file-safety-{case}"));
        let _ = std::fs::remove_dir_all(&root);
        let (user_data, dir) = (root.join("userData"), root.join("repo"));
        std::fs::create_dir_all(&user_data).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        git(&dir, &["config", "core.autocrlf", "false"]);
        commit(&dir, "one.txt");
        let settings = json!({ "runHooks": false, "allowSystemCredentials": false, "allowSavedCredentials": false });
        let repos = json!({ "version": 1, "repos": [{ "id": REPO, "name": "repo", "path": dir, "addedAt": "", "settings": settings }] });
        std::fs::write(user_data.join("repositories.json"), repos.to_string()).unwrap();
        let env = Env {
            version: "0.0.0".into(),
            encryption_available: false,
            user_data,
            op_log: None,
            home: None,
            secrets_key: None,
            github_ca: None,
            host: None,
            dev_menus: false,
        };
        World { root, dir, env }
    }

    async fn call(&self, channel: &str, mut req: Value) -> Value {
        req["repoId"] = json!(REPO);
        dispatch(channel, &req, &self.env).await.unwrap()
    }

    async fn ok(&self, channel: &str, req: Value) -> Value {
        let res = self.call(channel, req).await;
        assert_eq!(res["ok"], true, "{channel}: {res}");
        res["data"].clone()
    }

    async fn error(&self, channel: &str, req: Value) -> String {
        let res = self.call(channel, req).await;
        assert_eq!(res["ok"], false, "{channel} should be refused: {res}");
        res["error"]["code"].as_str().unwrap().to_string()
    }

    /// A file where the backup folder belongs: no backup can be made.
    fn without_backups(&self) {
        std::fs::write(self.env.user_data.join("discard-backups"), "in the way").unwrap();
    }

    fn write(&self, file: &str, bytes: impl AsRef<[u8]>) {
        std::fs::write(self.dir.join(file), bytes).unwrap();
    }

    fn read(&self, file: &str) -> Vec<u8> {
        std::fs::read(self.dir.join(file)).unwrap()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

/// The copy of `file` in the backup folder an answer names.
fn copy_in(answer: &Value, file: &str) -> Vec<u8> {
    let dir = answer["backupDir"].as_str().expect("a backup folder");
    std::fs::read(Path::new(dir).join(file)).expect("a backup copy")
}

#[tokio::test]
async fn discard_keeps_a_copy() {
    let w = World::new("discard");
    let committed = w.read("one.txt");
    w.write("one.txt", "changed");
    w.write("new.txt", "never committed");
    let done = w
        .ok(
            "git:discard",
            json!({ "paths": ["one.txt", "new.txt"], "confirmed": true }),
        )
        .await;
    assert_eq!(done["backedUp"], 2);
    assert_eq!(copy_in(&done, "one.txt"), b"changed");
    assert_eq!(copy_in(&done, "new.txt"), b"never committed");
    assert_eq!(w.read("one.txt"), committed);
    assert!(!w.dir.join("new.txt").exists());
}

#[tokio::test]
async fn discard_stops_without_its_backup() {
    let w = World::new("discard-refused");
    w.write("one.txt", "changed");
    w.write("new.txt", "never committed");
    w.without_backups();
    let code = w
        .error(
            "git:discard",
            json!({ "paths": ["one.txt", "new.txt"], "confirmed": true }),
        )
        .await;
    assert_eq!(code, "backup-failed");
    assert_eq!(w.read("one.txt"), b"changed");
    assert_eq!(w.read("new.txt"), b"never committed");
}

/// Nothing is there to copy, so nothing can go wrong with a copy.
#[tokio::test]
async fn discard_brings_a_deleted_file_back() {
    let w = World::new("discard-deleted");
    let committed = w.read("one.txt");
    std::fs::remove_file(w.dir.join("one.txt")).unwrap();
    w.without_backups();
    w.ok(
        "git:discard",
        json!({ "paths": ["one.txt"], "confirmed": true }),
    )
    .await;
    assert_eq!(w.read("one.txt"), committed);
}

#[tokio::test]
async fn a_file_that_is_not_utf8_is_not_saved_over() {
    let w = World::new("windows-1252");
    let before = b"caf\xe9 na\xefve\r\n";
    w.write("old.txt", before);
    let read = w.ok("gh:readLocalFile", json!({ "path": "old.txt" })).await;
    assert_eq!(read["notUtf8"], true, "{read}");
    let text = format!("{}x\n", read["content"].as_str().unwrap());
    let code = w
        .error(
            "code:writeFile",
            json!({ "path": "old.txt", "content": text, "create": false, "original": read["content"] }),
        )
        .await;
    assert_eq!(code, "not-utf8");
    assert_eq!(w.read("old.txt"), before);
}

#[tokio::test]
async fn editing_utf8_changes_only_what_was_typed() {
    let w = World::new("utf8");
    w.write("bom.txt", "\u{feff}café\r\nnaïve\r\n");
    let read = w.ok("gh:readLocalFile", json!({ "path": "bom.txt" })).await;
    assert!(read.get("notUtf8").is_none(), "{read}");
    // The editor works with \n.
    let original = read["content"].as_str().unwrap().replace("\r\n", "\n");
    let text = original.clone() + "x\n";
    w.ok(
        "code:writeFile",
        json!({ "path": "bom.txt", "content": text, "create": false, "original": original }),
    )
    .await;
    assert_eq!(
        w.read("bom.txt"),
        "\u{feff}café\r\nnaïve\r\nx\r\n".as_bytes()
    );
}

/// Another program saved the file while it was edited here. Up to v1.1.2 its change was written over.
#[tokio::test]
async fn a_change_made_elsewhere_is_not_saved_over() {
    let w = World::new("outside");
    w.write("one.txt", "a\n");
    let mut save =
        json!({ "path": "one.txt", "content": "a\nmine\n", "create": false, "original": "a\n" });
    w.write("one.txt", "a\ntheirs\n");
    let staged = git(&w.dir, &["diff", "--cached", "--name-only"]);
    let code = w.error("code:writeFile", save.clone()).await;
    assert_eq!(code, "file-changed");
    assert_eq!(w.read("one.txt"), b"a\ntheirs\n");
    assert_eq!(
        git(&w.dir, &["diff", "--cached", "--name-only"]),
        staged,
        "nothing is staged"
    );
    // Agreed to: their version is kept as a copy.
    save["confirmed"] = json!(true);
    let done = w.ok("code:writeFile", save).await;
    assert_eq!(copy_in(&done, "one.txt"), b"a\ntheirs\n");
    assert_eq!(w.read("one.txt"), b"a\nmine\n");
}

#[tokio::test]
async fn overwriting_stops_without_its_backup() {
    let w = World::new("outside-refused");
    w.write("one.txt", "theirs\n");
    w.without_backups();
    let code = w
        .error(
            "code:writeFile",
            json!({ "path": "one.txt", "content": "mine\n", "create": false, "original": "a\n", "confirmed": true }),
        )
        .await;
    assert_eq!(code, "backup-failed");
    assert_eq!(w.read("one.txt"), b"theirs\n");
}

/// Nothing of another program's is lost, so nothing is asked and no copy is made: a second save in a row,
/// the same change made elsewhere, and other line endings, which are kept.
#[tokio::test]
async fn saving_asks_only_when_a_change_would_be_lost() {
    let w = World::new("outside-same");
    w.without_backups();
    let save = |original: &str, content: &str| json!({ "path": "one.txt", "content": content, "create": false, "original": original });
    w.write("one.txt", "a\n");
    w.ok("code:writeFile", save("a\n", "a\nb\n")).await;
    w.ok("code:writeFile", save("a\nb\n", "a\nb\nc\n")).await;
    w.write("one.txt", "a\nb\nc\nd\n");
    w.ok("code:writeFile", save("a\nb\nc\n", "a\nb\nc\nd\n"))
        .await;
    w.write("one.txt", "a\r\nb\r\n");
    w.ok("code:writeFile", save("a\nb\n", "a\nb\nc\n")).await;
    assert_eq!(w.read("one.txt"), b"a\r\nb\r\nc\r\n");
}

/// Every edit says which text it started from, so none can skip the check.
#[tokio::test]
async fn an_edit_without_its_original_is_refused() {
    let w = World::new("outside-unknown");
    let before = w.read("one.txt");
    w.error(
        "code:writeFile",
        json!({ "path": "one.txt", "content": "mine\n", "create": false }),
    )
    .await;
    assert_eq!(w.read("one.txt"), before);
    w.ok(
        "code:writeFile",
        json!({ "path": "new.txt", "content": "new\n", "create": true }),
    )
    .await;
    assert_eq!(w.read("new.txt"), b"new\n");
}

/// Only the first megabyte is read; it may end in the middle of a letter.
#[tokio::test]
async fn a_large_utf8_file_is_still_utf8() {
    let w = World::new("large");
    w.write("large.txt", "a".repeat(1024 * 1024 - 1) + "é and more");
    let read = w
        .ok("gh:readLocalFile", json!({ "path": "large.txt" }))
        .await;
    assert_eq!(read["truncated"], true);
    assert!(read.get("notUtf8").is_none());
}

#[tokio::test]
async fn delete_keeps_a_copy() {
    let w = World::new("delete");
    w.write(".gitignore", "secret.env\n");
    w.write("one.txt", "changed");
    w.write("new.txt", "never committed");
    w.write("secret.env", "ignored");
    for (file, text) in [
        ("one.txt", "changed"),
        ("new.txt", "never committed"),
        ("secret.env", "ignored"),
    ] {
        let done = w
            .ok(
                "code:deleteFile",
                json!({ "path": file, "confirmed": true }),
            )
            .await;
        assert!(!w.dir.join(file).exists(), "{file} is still there");
        assert_eq!(copy_in(&done, file), text.as_bytes());
    }
}

#[tokio::test]
async fn delete_stops_without_its_backup() {
    let w = World::new("delete-refused");
    w.write("new.txt", "never committed");
    w.without_backups();
    let code = w
        .error(
            "code:deleteFile",
            json!({ "path": "new.txt", "confirmed": true }),
        )
        .await;
    assert_eq!(code, "backup-failed");
    assert_eq!(w.read("new.txt"), b"never committed");
}

/// Both branches changed the second line of a Windows-1252 file: a merge leaves it in conflict.
fn conflict(w: &World) -> Vec<u8> {
    conflict_in(w, "old.txt", b"caf\xe9\n")
}

/// The same for any file: what it starts with is the same on both branches.
fn conflict_in(w: &World, file: &str, start: &[u8]) -> Vec<u8> {
    let save = |line: &str| w.write(file, [start, line.as_bytes()].concat());
    save("base\n");
    git(&w.dir, &["add", "."]);
    git(&w.dir, &["commit", "-qm", "base"]);
    git(&w.dir, &["checkout", "-qb", "other"]);
    save("theirs\n");
    git(&w.dir, &["commit", "-qam", "theirs"]);
    git(&w.dir, &["checkout", "-q", "main"]);
    save("ours\n");
    git(&w.dir, &["commit", "-qam", "ours"]);
    let merge = std::process::Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
        .args(["merge", "-q", "other"])
        .current_dir(&w.dir)
        .output()
        .expect("git");
    assert!(!merge.status.success(), "the merge should stop");
    w.read(file)
}

#[tokio::test]
async fn a_conflict_that_is_not_utf8_is_not_saved_over() {
    let w = World::new("conflict");
    let before = conflict(&w);
    let file = w.ok("conflict:get", json!({ "path": "old.txt" })).await;
    assert_eq!(file["hasMarkers"], true, "{file}");
    assert_eq!(file["notUtf8"], true, "{file}");
    let code = w
        .error(
            "conflict:write",
            json!({ "path": "old.txt", "content": "caf\u{fffd}\nours\n", "original": file["content"] }),
        )
        .await;
    assert_eq!(code, "not-utf8");
    assert_eq!(w.read("old.txt"), before);
}

/// Git writes a whole side itself, so that stays possible.
#[tokio::test]
async fn a_whole_side_keeps_its_letters() {
    let w = World::new("conflict-side");
    conflict(&w);
    w.ok(
        "conflict:takeSide",
        json!({ "path": "old.txt", "side": "theirs" }),
    )
    .await;
    assert_eq!(w.read("old.txt"), b"caf\xe9\ntheirs\n");
    w.ok("conflict:markResolved", json!({ "path": "old.txt" }))
        .await;
    assert_eq!(git(&w.dir, &["ls-files", "-u"]), "");
}

#[tokio::test]
async fn a_utf8_conflict_is_still_saved() {
    let w = World::new("conflict-utf8");
    conflict(&w);
    w.write(
        "old.txt",
        "café\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> other\n",
    );
    let file = w.ok("conflict:get", json!({ "path": "old.txt" })).await;
    assert!(file.get("notUtf8").is_none(), "{file}");
    w.ok(
        "conflict:write",
        json!({ "path": "old.txt", "content": "café\nours\n", "original": file["content"] }),
    )
    .await;
    assert_eq!(w.read("old.txt"), "café\nours\n".as_bytes());
}

/// Another program saved the file while its conflict was resolved here. Up to v1.1.2 that was written over.
#[tokio::test]
async fn a_conflict_changed_elsewhere_is_not_saved_over() {
    let w = World::new("conflict-outside");
    conflict_in(&w, "a.txt", b"start\n");
    let shown = w.ok("conflict:get", json!({ "path": "a.txt" })).await;
    let mut save =
        json!({ "path": "a.txt", "content": "start\nmine\n", "original": shown["content"] });
    w.write("a.txt", "start\nby hand\n");
    assert_eq!(
        w.error("conflict:write", save.clone()).await,
        "file-changed"
    );
    assert_eq!(w.read("a.txt"), b"start\nby hand\n");
    let files = w.ok("conflict:overview", json!({})).await["files"].clone();
    assert_eq!(files[0]["canUndo"], false, "nothing was done: {files}");
    // Agreed to: their version is kept as a copy.
    save["confirmed"] = json!(true);
    let done = w.ok("conflict:write", save).await;
    assert_eq!(copy_in(&done, "a.txt"), b"start\nby hand\n");
    assert_eq!(w.read("a.txt"), b"start\nmine\n");
}

/// One side replaces the whole file. A binary file isn't shown, so what is in neither side came from elsewhere.
#[tokio::test]
async fn a_side_does_not_replace_a_change_made_elsewhere() {
    for (case, start) in [
        ("text", &b"start\n"[..]),
        ("latin1", &b"caf\xe9\n"[..]),
        ("binary", &b"\x89PNG\0\0\n"[..]),
    ] {
        let w = World::new(&format!("side-outside-{case}"));
        conflict_in(&w, "a.dat", start);
        let shown = w.ok("conflict:get", json!({ "path": "a.dat" })).await;
        assert_eq!(shown["binary"], case == "binary", "{shown}");
        let by_hand = [start, b"by hand\n"].concat();
        w.write("a.dat", &by_hand);
        let mut take = json!({ "path": "a.dat", "side": "ours", "original": shown["content"] });
        assert_eq!(
            w.error("conflict:takeSide", take.clone()).await,
            "file-changed",
            "{case}"
        );
        assert_eq!(w.read("a.dat"), by_hand, "{case}");
        take["confirmed"] = json!(true);
        let done = w.ok("conflict:takeSide", take).await;
        assert_eq!(copy_in(&done, "a.dat"), by_hand, "{case}");
        assert_eq!(w.read("a.dat"), [start, b"ours\n"].concat(), "{case}");
    }
}

/// Already resolved in another editor when the page read it. A whole side is taken without showing that text.
#[tokio::test]
async fn a_side_does_not_replace_what_was_resolved_elsewhere() {
    let w = World::new("side-resolved");
    conflict_in(&w, "a.txt", b"start\n");
    w.write("a.txt", "start\nboth\n");
    let shown = w.ok("conflict:get", json!({ "path": "a.txt" })).await;
    let take = json!({ "path": "a.txt", "side": "ours", "original": shown["content"] });
    assert_eq!(w.error("conflict:takeSide", take).await, "file-changed");
    assert_eq!(w.read("a.txt"), b"start\nboth\n");
    // Its text is shown before it is edited by hand, so saving that edit doesn't ask.
    let save = json!({ "path": "a.txt", "content": "start\nmine\n", "original": shown["content"] });
    w.ok("conflict:write", save).await;
    assert_eq!(w.read("a.txt"), b"start\nmine\n");
}

#[tokio::test]
async fn a_conflict_is_not_replaced_without_its_backup() {
    let w = World::new("conflict-outside-refused");
    conflict_in(&w, "a.txt", b"start\n");
    w.write("a.txt", "by hand\n");
    w.without_backups();
    for (channel, mut req) in [
        ("conflict:write", json!({ "content": "mine\n" })),
        ("conflict:takeSide", json!({ "side": "theirs" })),
    ] {
        req["path"] = json!("a.txt");
        req["original"] = json!("shown\n");
        req["confirmed"] = json!(true);
        assert_eq!(w.error(channel, req).await, "backup-failed", "{channel}");
        assert_eq!(w.read("a.txt"), b"by hand\n", "{channel}");
    }
}

/// Nothing of another program's is lost: an untouched conflict, a second save in a row, and the same change
/// made elsewhere. No copy is made, so a missing backup folder is no trouble.
#[tokio::test]
async fn resolving_asks_only_when_a_change_would_be_lost() {
    for (case, start) in [("text", &b"start\n"[..]), ("binary", &b"\0\n"[..])] {
        let w = World::new(&format!("conflict-same-{case}"));
        conflict_in(&w, "a.dat", start);
        w.without_backups();
        for side in ["ours", "theirs"] {
            let shown = w.ok("conflict:get", json!({ "path": "a.dat" })).await;
            w.ok(
                "conflict:takeSide",
                json!({ "path": "a.dat", "side": side, "original": shown["content"] }),
            )
            .await;
            assert_eq!(
                w.read("a.dat"),
                [start, side.as_bytes(), b"\n"].concat(),
                "{case}"
            );
        }
    }
    let w = World::new("conflict-same-saves");
    conflict_in(&w, "a.txt", b"start\n");
    w.without_backups();
    let shown = w.ok("conflict:get", json!({ "path": "a.txt" })).await["content"].clone();
    let save = |original: Value, content: &str| json!({ "path": "a.txt", "content": content, "original": original });
    w.ok("conflict:write", save(shown, "one\n")).await;
    w.ok("conflict:write", save(json!("one\n"), "one\ntwo\n"))
        .await;
    w.write("a.txt", "one\r\ntwo\r\nthree\r\n");
    w.ok(
        "conflict:write",
        save(json!("one\ntwo\n"), "one\ntwo\nthree\n"),
    )
    .await;
}

/// "Undo reset" puts back everything the reset moved. In v1.1.1 it moved only the branch: after a mixed or
/// a keep reset the undone commit stayed staged in reverse, and the next commit would have taken it away.
#[tokio::test]
async fn undoing_a_reset_leaves_only_the_edits() {
    for mode in ["soft", "mixed", "keep", "hard"] {
        let w = World::new(&format!("undo-reset-{mode}"));
        let to = commit(&w.dir, "two.txt");
        w.write("one.txt", "second version");
        git(&w.dir, &["commit", "-qam", "Change one.txt"]);
        let tip = commit(&w.dir, "three.txt");
        w.write("two.txt", "not committed");
        let done = w
            .ok(
                "history:reset",
                json!({ "hash": to, "mode": mode, "expectedHead": tip, "confirmed": true }),
            )
            .await;
        assert_eq!(git(&w.dir, &["rev-parse", "HEAD"]), to, "{mode}");
        w.ok(
            "history:undoReset",
            json!({ "previousOid": tip, "mode": mode, "wipRef": done["wipRef"], "confirmed": true }),
        )
        .await;
        assert_eq!(git(&w.dir, &["rev-parse", "HEAD"]), tip, "{mode}");
        assert_eq!(
            git(&w.dir, &["status", "--porcelain"]),
            "M two.txt",
            "{mode}"
        );
        assert_eq!(w.read("two.txt"), b"not committed", "{mode}");
        assert_eq!(w.read("one.txt"), b"second version", "{mode}");
        assert!(w.dir.join("three.txt").exists(), "{mode}");
    }
}
