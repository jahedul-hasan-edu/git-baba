//! Channels ported to Rust. Each one is switched on only after `npm run gate` replays every
//! case recorded from the original (src/main) and they all match.
//! To add a unit: write the handler, add its channel to `CHANNELS` and `dispatch`, add inputs to
//! cases/inputs.jsonl, run `npm run record`, then `npm run gate`.

mod account_ops;
mod account_signin;
mod accounts;
mod app_info;
pub mod auth;
mod auto_sign_in;
mod branch_flows;
mod branches;
mod clone;
mod code;
mod commit;
pub mod common;
mod confirm;
mod conflicts;
mod create;
mod gh_apps;
mod git_misc;
mod git_read;
pub(crate) mod github;
mod github_access;
mod github_account;
mod github_actions;
mod github_admin;
mod github_cli;
mod github_keys;
mod github_merge;
mod github_ops;
mod github_pr_write;
mod github_prs;
mod github_security;
mod gpg_local;
mod history;
mod history_actions;
mod notify;
/// The notification poller and its window events (started by the app).
pub mod notifications {
    pub use super::notify::{run, set_emitter};
}
pub mod picks;
mod pr;
mod provider_detect;
mod providers;
mod pull;
mod push;
mod repo_ops;
mod repo_secrets;
mod repos;
mod shell;
mod shells;
mod sign_in;
mod ssh;
mod staging;
mod terminal;
mod tokens;
mod transplant;
pub mod vault;
mod worktrees;

use common::Outcome;
use serde_json::{json, Value};
use std::path::PathBuf;

/// What a ported handler may read from the running app.
#[derive(Clone, Debug)]
pub struct Env {
    pub version: String,
    /// Whether secrets can be stored (an OS-keychain key is present).
    pub encryption_available: bool,
    /// The app's data folder (repositories.json and friends).
    pub user_data: PathBuf,
    /// Where operations go for the history (`ctx.recordOperation`); the sidecar owns that log.
    /// Each message: { repoId, repoName, operation, status, summary }.
    pub op_log: Option<tokio::sync::mpsc::UnboundedSender<Value>>,
    /// The home folder for SSH keys and global git settings: None for the user's own. The gate
    /// points it at its fixtures.
    pub home: Option<PathBuf>,
    /// The master key (base64) of the sidecar's secret files: saved sign-ins. None without a keychain.
    pub secrets_key: Option<String>,
    /// Tests only: the one CA the GitHub client trusts (the gate's local stand-in), as PEM.
    /// None in the app: the system's trust store.
    pub github_ca: Option<String>,
    /// The app's shell services (dialogs, clipboard, opening files): None when headless (tests),
    /// where every call fails as the headless recording's host does.
    pub host: Option<HostHandle>,
    /// The developer "View" menu is offered (debug builds; `chrome.devMenus`).
    pub dev_menus: bool,
}

/// The Tauri app, for shell services (host.rs).
#[derive(Clone)]
pub struct HostHandle(pub tauri::AppHandle);

impl std::fmt::Debug for HostHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HostHandle")
    }
}

impl Env {
    /// A host call (src/main/host.ts through the sidecar): the same methods and answers.
    /// An event for the window (gg:progress, gg:term); nothing when headless.
    pub fn emit(&self, channel: &str, payload: Value) {
        if let Some(h) = &self.host {
            use tauri::Emitter;
            let _ = h.0.emit(channel, payload);
        }
    }

    pub async fn host_call(&self, method: &str, args: &[Value]) -> Result<Value, String> {
        match &self.host {
            Some(h) => crate::host::call(&h.0, method, args).await,
            None => Err("headless recording".into()),
        }
    }
}

/// Every channel Rust answers. Anything else goes to the Node sidecar.
pub const CHANNELS: &[&str] = &[
    "app:info",
    "repo:setupGitHubApp",
    "term:create",
    "term:write",
    "term:resize",
    "term:kill",
    "term:busy",
    "term:shells",
    "term:admin",
    "create:start",
    "create:authenticate",
    "create:retry",
    "create:fix",
    "create:cancel",
    "clone:listRepos",
    "clone:resolveFolder",
    "clone:start",
    "clone:authenticate",
    "clone:cancel",
    "clone:removeLeftover",
    "pr:prepare",
    "pr:create",
    "accounts:cliStatus",
    "accounts:browserLoginStart",
    "accounts:browserLoginFinish",
    "accounts:browserLoginCancel",
    "accounts:addFromCli",
    "accounts:sshWhoAmI",
    "accounts:addSsh",
    "gh:browserLoginStart",
    "gh:browserLoginWait",
    "gh:browserLoginCancel",
    "gh:localGpg",
    "gh:localGpgGenerate",
    "gh:localGpgExport",
    "repo:addExisting",
    "repo:relocate",
    "repo:create",
    "repo:remove",
    "repo:duplicate",
    "repo:setAccount",
    "repo:authOptions",
    "repo:cloneAuthOptions",
    "repo:accessOverview",
    "git:transplantPreview",
    "git:transplant",
    "git:transplantPick",
    "git:worktreeOpen",
    "git:worktreeRestore",
    "gh:appsList",
    "gh:appsAdd",
    "gh:appsRemove",
    "gh:appsInstallations",
    "gh:appsInstallationRepos",
    "gh:adminAppStatus",
    "gh:adminLinkApp",
    "gh:adminUnlinkApp",
    "gh:acctCredentials",
    "accounts:appKeyHandle",
    "github:loadKeyFile",
    "github:pickKeyFolder",
    "github:listKeyFolder",
    "github:loadKeyPath",
    "github:putKey",
    "github:discardKey",
    "github:detectApp",
    "github:validateApp",
    "github:generateToken",
    "github:revealToken",
    "github:copyToken",
    "github:revokeToken",
    "github:discardToken",
    "github:tokenList",
    "github:tokenRevoke",
    "github:tokenRevokeAll",
    "github:tokenClearFinished",
    "app:copyText",
    "app:readClipboard",
    "app:clipboardText",
    "app:quit",
    "app:unsaved",
    "app:menus",
    "app:window",
    "app:menuPopup",
    "app:titleBar",
    "app:checkUpdate",
    "shell:openExternal",
    "repo:openInEditor",
    "graph:reveal",
    "git:worktreeReveal",
    "dialog:pickDirectory",
    "history:pickWorktreeDir",
    "history:copyPatch",
    "history:savePatch",
    "code:writeFile",
    "code:deleteFile",
    "code:remoteImage",
    "ssh:loadPublicKeyFile",
    "ssh:pickKeyFile",
    "accounts:list",
    "accounts:add",
    "accounts:authenticate",
    "accounts:setActive",
    "accounts:remove",
    "accounts:signOut",
    "accounts:forgetCredential",
    "session:status",
    "session:signIn",
    "session:signOut",
    "repo:list",
    "repo:summary",
    "repo:setFavorite",
    "repo:contributors",
    "repo:forgetSecrets",
    "repo:updateSettings",
    "repo:autoSignIn",
    "git:status",
    "git:identity",
    "git:branches",
    "git:log",
    "git:stashList",
    "git:remotes",
    "git:branchOrigins",
    "graph:refs",
    "graph:tips",
    "graph:recentTags",
    "graph:authors",
    "graph:log",
    "graph:decorate",
    "graph:commit",
    "graph:compare",
    "graph:fileAt",
    "graph:blame",
    "git:diffFile",
    "history:worktrees",
    "graph:branchChanges",
    "graph:mergeForecast",
    "code:info",
    "code:tree",
    "code:lastCommits",
    "code:file",
    "code:search",
    "code:bytes",
    "code:fileHistory",
    "git:stage",
    "git:unstage",
    "git:stageAll",
    "git:unstageAll",
    "git:discard",
    "git:applySelection",
    "git:stashPush",
    "git:stashApply",
    "git:stashDrop",
    "git:createBranch",
    "git:renameBranch",
    "git:switchBranch",
    "git:deleteBranch",
    "commit:prepare",
    "commit:execute",
    "push:prepare",
    "push:execute",
    "git:fetch",
    "pull:prepare",
    "pull:execute",
    "pull:cancel",
    "git:switchPreview",
    "git:switchExecute",
    "git:switchSession",
    "git:switchFinish",
    "git:switchUndo",
    "git:mergePreview",
    "git:mergeExecute",
    "git:fastForwardBranch",
    "git:publishPreview",
    "git:publishExecute",
    "git:deletePreview",
    "git:deleteExecute",
    "ssh:listKeys",
    "ssh:matchPublicKey",
    "ssh:useForRepo",
    "ssh:generateKey",
    "ssh:testConnection",
    "ssh:signingConfig",
    "ssh:useForSigning",
    "history:cherryPick",
    "history:revert",
    "history:resetPreview",
    "history:reset",
    "history:undoReset",
    "history:rebasePreview",
    "history:rebase",
    "history:checkout",
    "history:createTag",
    "history:addWorktree",
    "history:remoteUrl",
    "push:dropFilePreview",
    "push:dropFile",
    "push:undoDropFile",
    "push:recheck",
    "conflict:get",
    "conflict:write",
    "conflict:takeSide",
    "conflict:markResolved",
    "conflict:overview",
    "conflict:takeSideAll",
    "conflict:markAllResolved",
    "conflict:undo",
    "conflict:prepareContinue",
    "conflict:continue",
    "conflict:abort",
    "gh:context",
    "gh:prChecks",
    "gh:prCommits",
    "gh:prFiles",
    "gh:prMetadata",
    "gh:repoTags",
    "gh:remoteAhead",
    "gh:prList",
    "gh:prDetails",
    "gh:refChecks",
    "gh:prCompare",
    "gh:workflows",
    "gh:runs",
    "gh:runJobs",
    "gh:jobLogs",
    "gh:jobAnnotations",
    "gh:rerunJob",
    "gh:runAction",
    "gh:labelGates",
    "gh:dispatchInfo",
    "gh:templates",
    "gh:templatePropose",
    "gh:templateApply",
    "gh:readLocalFile",
    "gh:prEdit",
    "gh:prState",
    "gh:prComment",
    "gh:prEditComment",
    "gh:prReply",
    "gh:prResolveThread",
    "gh:prReviewComment",
    "gh:prSubmitReview",
    "gh:prReviewers",
    "gh:prAssignees",
    "gh:prLabels",
    "gh:labelCreate",
    "gh:prMilestone",
    "gh:prCreate",
    "gh:secOverview",
    "gh:secSetting",
    "gh:codeScanning",
    "gh:codeScanningAlert",
    "gh:codeScanningUpdate",
    "gh:dependabot",
    "gh:dependabotUpdate",
    "gh:dependabotPrs",
    "gh:dependabotCommand",
    "gh:repoOverview",
    "gh:acctProfile",
    "gh:acctRepos",
    "gh:acctUpdateProfile",
    "gh:acctEmails",
    "gh:acctSshKeys",
    "gh:acctGpgKeys",
    "gh:acctGpgKeyList",
    "gh:adminSecrets",
    "gh:adminSecretUsage",
    "gh:adminCreateEnv",
    "gh:adminDeployKeys",
    "gh:adminBranches",
    "gh:adminTags",
    "gh:adminCommits",
    "gh:dispatch",
    "gh:adminPutSecret",
    "gh:adminDeleteSecret",
    "gh:adminAddDeployKey",
    "gh:adminDeleteDeployKey",
    "gh:adminDeleteRepo",
    "gh:acctAddSshKey",
    "gh:acctDeleteSshKey",
    "gh:acctAddGpgKey",
    "gh:acctDeleteGpgKey",
    "gh:preMerge",
    "gh:merge",
    "gh:access",
    "gh:prAccessDiagnose",
    "gh:cliStatus",
    "gh:prCli",
    "gh:prCreateCli",
    "git:setIdentity",
    "git:removeRemote",
    "git:changeStats",
    "git:setRemote",
    "history:list",
    "history:clear",
    "providers:connections",
    "providers:connect",
    "providers:repos",
    "providers:remove",
    "notify:feed",
    "notify:page",
    "notify:markAllRead",
    "notify:clear",
    "notify:refresh",
    "notify:setPrefs",
    "git:worktrees",
    "git:worktreeAdd",
    "git:worktreeRemove",
    "git:worktreeLock",
    "git:worktreePrune",
    "git:worktreeSync",
    "git:worktreeSetBase",
    "git:worktreeRestoreInfo",
    "git:checkRemoteChange",
];

/// Runs a ported channel. `None` = not ported, or the port hands this call to the original.
/// Returns the same `Result` envelope as src/main/ipc/register.ts.
pub async fn dispatch(channel: &str, payload: &Value, env: &Env) -> Option<Value> {
    let outcome = match channel {
        "app:info" => Outcome::Ok(app_info::app_info(env).await),
        "repo:setupGitHubApp" => Box::pin(gh_apps::setup_github_app(payload, env)).await,
        "term:create" => Box::pin(terminal::create(payload, env)).await,
        "term:write" => Box::pin(terminal::write(payload, env)).await,
        "term:resize" => Box::pin(terminal::resize(payload, env)).await,
        "term:kill" => Box::pin(terminal::kill(payload, env)).await,
        "term:busy" => Box::pin(terminal::busy(payload, env)).await,
        "term:shells" => Box::pin(terminal::list(payload, env)).await,
        "term:admin" => Box::pin(terminal::admin(payload, env)).await,
        "create:start" => Box::pin(create::start(payload, env)).await,
        "create:authenticate" => Box::pin(create::authenticate(payload, env)).await,
        "create:retry" => Box::pin(create::retry(payload, env)).await,
        "create:fix" => Box::pin(create::fix(payload, env)).await,
        "create:cancel" => Box::pin(create::cancel(payload, env)).await,
        "clone:listRepos" => Box::pin(clone::list_repos(payload, env)).await,
        "clone:resolveFolder" => Box::pin(clone::resolve_folder(payload, env)).await,
        "clone:start" => Box::pin(clone::start(payload, env)).await,
        "clone:authenticate" => Box::pin(clone::authenticate(payload, env)).await,
        "clone:cancel" => Box::pin(clone::cancel(payload, env)).await,
        "clone:removeLeftover" => Box::pin(clone::remove_leftover(payload, env)).await,
        "pr:prepare" => Box::pin(pr::prepare(payload, env)).await,
        "pr:create" => Box::pin(pr::create(payload, env)).await,
        "accounts:cliStatus" => Box::pin(account_signin::cli_status(payload, env)).await,
        "accounts:browserLoginStart" => {
            Box::pin(account_signin::browser_login_start(payload, env)).await
        }
        "accounts:browserLoginFinish" => {
            Box::pin(account_signin::browser_login_finish(payload, env)).await
        }
        "accounts:browserLoginCancel" => {
            Box::pin(account_signin::browser_login_cancel(payload, env)).await
        }
        "accounts:addFromCli" => Box::pin(account_signin::add_from_cli(payload, env)).await,
        "accounts:sshWhoAmI" => Box::pin(account_signin::ssh_who_am_i_channel(payload, env)).await,
        "accounts:addSsh" => Box::pin(account_signin::add_ssh(payload, env)).await,
        "gh:browserLoginStart" => {
            Box::pin(account_signin::gh_browser_login_start(payload, env)).await
        }
        "gh:browserLoginWait" => {
            Box::pin(account_signin::gh_browser_login_wait(payload, env)).await
        }
        "gh:browserLoginCancel" => {
            Box::pin(account_signin::gh_browser_login_cancel(payload, env)).await
        }
        "gh:localGpg" => Box::pin(gpg_local::status(payload, env)).await,
        "gh:localGpgGenerate" => Box::pin(gpg_local::generate(payload, env)).await,
        "gh:localGpgExport" => Box::pin(gpg_local::export_key(payload, env)).await,
        "repo:addExisting" => Box::pin(repo_ops::add_existing(payload, env)).await,
        "repo:relocate" => Box::pin(repo_ops::relocate(payload, env)).await,
        "repo:create" => Box::pin(repo_ops::create(payload, env)).await,
        "repo:remove" => Box::pin(repo_ops::remove(payload, env)).await,
        "repo:duplicate" => Box::pin(repo_ops::duplicate(payload, env)).await,
        "repo:setAccount" => Box::pin(repo_ops::set_account(payload, env)).await,
        "repo:authOptions" => Box::pin(repo_ops::auth_options(payload, env)).await,
        "repo:cloneAuthOptions" => Box::pin(repo_ops::clone_auth_options(payload, env)).await,
        "repo:accessOverview" => Box::pin(repo_ops::access_overview(payload, env)).await,
        "git:transplantPreview" => Box::pin(transplant::preview(payload, env)).await,
        "git:transplant" => Box::pin(transplant::transplant(payload, env)).await,
        "git:transplantPick" => Box::pin(transplant::pick(payload, env)).await,
        "git:worktreeOpen" => Box::pin(worktrees::open(payload, env)).await,
        "git:worktreeRestore" => Box::pin(worktrees::restore(payload, env)).await,
        "gh:appsList" => Box::pin(gh_apps::apps_list(payload, env)).await,
        "gh:appsAdd" => Box::pin(gh_apps::apps_add(payload, env)).await,
        "gh:appsRemove" => Box::pin(gh_apps::apps_remove(payload, env)).await,
        "gh:appsInstallations" => Box::pin(gh_apps::apps_installations(payload, env)).await,
        "gh:appsInstallationRepos" => {
            Box::pin(gh_apps::apps_installation_repos(payload, env)).await
        }
        "gh:adminAppStatus" => Box::pin(gh_apps::admin_app_status(payload, env)).await,
        "gh:adminLinkApp" => Box::pin(gh_apps::admin_link_app(payload, env)).await,
        "gh:adminUnlinkApp" => Box::pin(gh_apps::admin_unlink_app(payload, env)).await,
        "gh:acctCredentials" => Box::pin(gh_apps::acct_credentials(payload, env)).await,
        "accounts:appKeyHandle" => Box::pin(gh_apps::app_key_handle(payload, env)).await,
        "github:loadKeyFile" => Box::pin(github_keys::load_key_file(payload, env)).await,
        "github:pickKeyFolder" => Box::pin(github_keys::pick_key_folder(payload, env)).await,
        "github:listKeyFolder" => Box::pin(github_keys::list_key_folder(payload, env)).await,
        "github:loadKeyPath" => Box::pin(github_keys::load_key_path(payload, env)).await,
        "github:putKey" => Box::pin(github_keys::put_key(payload, env)).await,
        "github:discardKey" => Box::pin(github_keys::discard_key(payload, env)).await,
        "github:detectApp" => Box::pin(github_keys::detect_app(payload, env)).await,
        "github:validateApp" => Box::pin(github_keys::validate_app(payload, env)).await,
        "github:generateToken" => Box::pin(github_keys::generate_token(payload, env)).await,
        "github:revealToken" => Box::pin(github_keys::reveal_token(payload, env)).await,
        "github:copyToken" => Box::pin(github_keys::copy_token(payload, env)).await,
        "github:revokeToken" => Box::pin(github_keys::revoke_token(payload, env)).await,
        "github:discardToken" => Box::pin(github_keys::discard_token(payload, env)).await,
        "github:tokenList" => Box::pin(github_keys::token_list(payload, env)).await,
        "github:tokenRevoke" => Box::pin(github_keys::token_revoke(payload, env)).await,
        "github:tokenRevokeAll" => Box::pin(github_keys::token_revoke_all(payload, env)).await,
        "github:tokenClearFinished" => {
            Box::pin(github_keys::token_clear_finished(payload, env)).await
        }
        "app:copyText" => Box::pin(shell::copy_text(payload, env)).await,
        "app:readClipboard" => Box::pin(shell::read_clipboard(payload, env)).await,
        "app:clipboardText" => Box::pin(shell::clipboard_text(payload, env)).await,
        "app:quit" => Box::pin(shell::quit(payload, env)).await,
        "app:unsaved" => Box::pin(shell::unsaved(payload, env)).await,
        "app:menus" => Box::pin(shell::menus(payload, env)).await,
        "app:window" => Box::pin(shell::window_control(payload, env)).await,
        "app:menuPopup" => Box::pin(shell::menu_popup(payload, env)).await,
        "app:titleBar" => Box::pin(shell::title_bar(payload, env)).await,
        "app:checkUpdate" => Box::pin(shell::check_update(payload, env)).await,
        "shell:openExternal" => Box::pin(shell::open_external(payload, env)).await,
        "repo:openInEditor" => Box::pin(shell::open_in_editor(payload, env)).await,
        "graph:reveal" => Box::pin(shell::graph_reveal(payload, env)).await,
        "git:worktreeReveal" => Box::pin(shell::worktree_reveal(payload, env)).await,
        "dialog:pickDirectory" => Box::pin(shell::pick_directory(payload, env)).await,
        "history:pickWorktreeDir" => Box::pin(shell::pick_worktree_dir(payload, env)).await,
        "history:copyPatch" => Box::pin(shell::copy_patch(payload, env)).await,
        "history:savePatch" => Box::pin(shell::save_patch(payload, env)).await,
        "code:writeFile" => Box::pin(shell::write_file(payload, env)).await,
        "code:deleteFile" => Box::pin(shell::delete_file(payload, env)).await,
        "code:remoteImage" => Box::pin(shell::remote_image(payload, env)).await,
        "ssh:loadPublicKeyFile" => Box::pin(ssh::load_public_key_file(payload, env)).await,
        "ssh:pickKeyFile" => Box::pin(ssh::pick_key_file(payload, env)).await,
        "accounts:list" => Box::pin(account_ops::list(payload, env)).await,
        "accounts:add" => Box::pin(account_ops::add(payload, env)).await,
        "accounts:authenticate" => Box::pin(account_ops::authenticate(payload, env)).await,
        "accounts:setActive" => Box::pin(account_ops::set_active(payload, env)).await,
        "accounts:remove" => Box::pin(account_ops::remove(payload, env)).await,
        "accounts:signOut" => Box::pin(account_ops::sign_out(payload, env)).await,
        "accounts:forgetCredential" => Box::pin(account_ops::forget_credential(payload, env)).await,
        "session:status" => Box::pin(account_ops::session_status_channel(payload, env)).await,
        "session:signIn" => Box::pin(account_ops::session_sign_in(payload, env)).await,
        "session:signOut" => Box::pin(account_ops::session_sign_out(payload, env)).await,
        "git:status" => Box::pin(git_read::status(payload, env)).await,
        "git:identity" => Box::pin(git_read::identity(payload, env)).await,
        "git:branches" => Box::pin(git_read::branches(payload, env)).await,
        "git:log" => Box::pin(git_read::log(payload, env)).await,
        "repo:list" => Box::pin(repos::list(payload, env)).await,
        "repo:summary" => Box::pin(repos::summary(payload, env)).await,
        "repo:setFavorite" => Box::pin(repos::set_favorite(payload, env)).await,
        "repo:contributors" => Box::pin(repos::contributors(payload, env)).await,
        "repo:forgetSecrets" => Box::pin(repos::forget_secrets(payload, env)).await,
        "repo:updateSettings" => Box::pin(repos::update_settings(payload, env)).await,
        "repo:autoSignIn" => Box::pin(auto_sign_in::auto_sign_in(payload, env)).await,
        "git:remotes" => Box::pin(git_read::remotes(payload, env)).await,
        "git:branchOrigins" => Box::pin(git_read::branch_origins(payload, env)).await,
        "graph:refs" => Box::pin(git_read::graph_refs(payload, env)).await,
        "graph:tips" => Box::pin(git_read::graph_tips(payload, env)).await,
        "graph:recentTags" => Box::pin(git_read::graph_recent_tags(payload, env)).await,
        "graph:authors" => Box::pin(git_read::graph_authors(payload, env)).await,
        "graph:log" => Box::pin(history::log(payload, env)).await,
        "graph:decorate" => Box::pin(history::decorate(payload, env)).await,
        "graph:commit" => Box::pin(history::commit(payload, env)).await,
        "graph:compare" => Box::pin(history::compare(payload, env)).await,
        "graph:fileAt" => Box::pin(history::file_at(payload, env)).await,
        "graph:blame" => Box::pin(history::blame(payload, env)).await,
        "git:diffFile" => Box::pin(code::diff_file(payload, env)).await,
        "history:worktrees" => Box::pin(code::worktrees(payload, env)).await,
        "graph:branchChanges" => Box::pin(code::branch_changes(payload, env)).await,
        "graph:mergeForecast" => Box::pin(code::merge_forecast(payload, env)).await,
        "code:info" => Box::pin(code::info(payload, env)).await,
        "code:tree" => Box::pin(code::tree(payload, env)).await,
        "code:lastCommits" => Box::pin(code::last_commits(payload, env)).await,
        "code:file" => Box::pin(code::file(payload, env)).await,
        "code:search" => Box::pin(code::search(payload, env)).await,
        "code:bytes" => Box::pin(code::bytes(payload, env)).await,
        "code:fileHistory" => Box::pin(code::file_history(payload, env)).await,
        "git:stage" => Box::pin(staging::stage(payload, env)).await,
        "git:unstage" => Box::pin(staging::unstage(payload, env)).await,
        "git:stageAll" => Box::pin(staging::stage_all(payload, env)).await,
        "git:unstageAll" => Box::pin(staging::unstage_all(payload, env)).await,
        "git:discard" => Box::pin(staging::discard(payload, env)).await,
        "git:applySelection" => Box::pin(staging::apply_selection(payload, env)).await,
        "git:stashPush" => Box::pin(staging::stash_push(payload, env)).await,
        "git:stashApply" => Box::pin(staging::stash_apply(payload, env)).await,
        "git:stashDrop" => Box::pin(staging::stash_drop(payload, env)).await,
        "git:createBranch" => Box::pin(branches::create(payload, env)).await,
        "git:renameBranch" => Box::pin(branches::rename(payload, env)).await,
        "git:switchBranch" => Box::pin(branches::switch(payload, env)).await,
        "git:deleteBranch" => Box::pin(branches::delete(payload, env)).await,
        "commit:prepare" => Box::pin(commit::prepare(payload, env)).await,
        "commit:execute" => Box::pin(commit::execute(payload, env)).await,
        "push:prepare" => Box::pin(push::prepare(payload, env)).await,
        "push:execute" => Box::pin(push::execute(payload, env)).await,
        "git:fetch" => Box::pin(pull::fetch(payload, env)).await,
        "pull:prepare" => Box::pin(pull::prepare(payload, env)).await,
        "pull:execute" => Box::pin(pull::execute(payload, env)).await,
        "pull:cancel" => Box::pin(pull::cancel(payload, env)).await,
        "git:switchPreview" => Box::pin(branch_flows::switch_preview(payload, env)).await,
        "git:switchExecute" => Box::pin(branch_flows::switch_execute(payload, env)).await,
        "git:switchSession" => Box::pin(branch_flows::switch_session(payload, env)).await,
        "git:switchFinish" => Box::pin(branch_flows::switch_finish(payload, env)).await,
        "git:switchUndo" => Box::pin(branch_flows::switch_undo(payload, env)).await,
        "git:mergePreview" => Box::pin(branch_flows::merge_preview(payload, env)).await,
        "git:mergeExecute" => Box::pin(branch_flows::merge_execute(payload, env)).await,
        "git:fastForwardBranch" => Box::pin(branch_flows::fast_forward_branch(payload, env)).await,
        "git:publishPreview" => Box::pin(branch_flows::publish_preview(payload, env)).await,
        "git:publishExecute" => Box::pin(branch_flows::publish_execute(payload, env)).await,
        "git:deletePreview" => Box::pin(branch_flows::delete_preview(payload, env)).await,
        "git:deleteExecute" => Box::pin(branch_flows::delete_execute(payload, env)).await,
        "ssh:listKeys" => Box::pin(ssh::list_keys(payload, env)).await,
        "ssh:matchPublicKey" => Box::pin(ssh::match_public_key(payload, env)).await,
        "ssh:useForRepo" => Box::pin(ssh::use_for_repo(payload, env)).await,
        "ssh:generateKey" => Box::pin(ssh::generate_key(payload, env)).await,
        "ssh:testConnection" => Box::pin(ssh::test_connection(payload, env)).await,
        "ssh:signingConfig" => Box::pin(ssh::signing_config(payload, env)).await,
        "ssh:useForSigning" => Box::pin(ssh::use_for_signing(payload, env)).await,
        "history:cherryPick" => Box::pin(history_actions::cherry_pick(payload, env)).await,
        "history:revert" => Box::pin(history_actions::revert(payload, env)).await,
        "history:resetPreview" => Box::pin(history_actions::reset_preview(payload, env)).await,
        "history:reset" => Box::pin(history_actions::reset(payload, env)).await,
        "history:undoReset" => Box::pin(history_actions::undo_reset(payload, env)).await,
        "history:rebasePreview" => Box::pin(history_actions::rebase_preview(payload, env)).await,
        "history:rebase" => Box::pin(history_actions::rebase(payload, env)).await,
        "history:checkout" => Box::pin(history_actions::checkout(payload, env)).await,
        "history:createTag" => Box::pin(history_actions::create_tag(payload, env)).await,
        "history:addWorktree" => Box::pin(history_actions::add_worktree(payload, env)).await,
        "history:remoteUrl" => Box::pin(history_actions::remote_url(payload, env)).await,
        "push:dropFilePreview" => Box::pin(history_actions::drop_file_preview(payload, env)).await,
        "push:dropFile" => Box::pin(history_actions::drop_file(payload, env)).await,
        "push:undoDropFile" => Box::pin(history_actions::undo_drop_file(payload, env)).await,
        "push:recheck" => Box::pin(history_actions::recheck(payload, env)).await,
        "conflict:get" => Box::pin(conflicts::get(payload, env)).await,
        "conflict:write" => Box::pin(conflicts::write(payload, env)).await,
        "conflict:takeSide" => Box::pin(conflicts::take_side(payload, env)).await,
        "conflict:markResolved" => Box::pin(conflicts::mark_resolved(payload, env)).await,
        "conflict:overview" => Box::pin(conflicts::overview(payload, env)).await,
        "conflict:takeSideAll" => Box::pin(conflicts::take_side_all(payload, env)).await,
        "conflict:markAllResolved" => Box::pin(conflicts::mark_all_resolved(payload, env)).await,
        "conflict:undo" => Box::pin(conflicts::undo(payload, env)).await,
        "conflict:prepareContinue" => Box::pin(conflicts::prepare_continue(payload, env)).await,
        "conflict:continue" => Box::pin(conflicts::continue_(payload, env)).await,
        "conflict:abort" => Box::pin(conflicts::abort(payload, env)).await,
        "gh:context" => Box::pin(github::context(payload, env)).await,
        "gh:prChecks" => Box::pin(github::pr_checks(payload, env)).await,
        "gh:prCommits" => Box::pin(github::pr_commits(payload, env)).await,
        "gh:prFiles" => Box::pin(github::pr_files(payload, env)).await,
        "gh:prMetadata" => Box::pin(github::pr_metadata(payload, env)).await,
        "gh:repoTags" => Box::pin(github::repo_tags(payload, env)).await,
        "gh:remoteAhead" => Box::pin(github::remote_ahead(payload, env)).await,
        "gh:prList" => Box::pin(github_prs::pr_list(payload, env)).await,
        "gh:prDetails" => Box::pin(github_prs::pr_details(payload, env)).await,
        "gh:refChecks" => Box::pin(github_prs::ref_checks(payload, env)).await,
        "gh:prCompare" => Box::pin(github_prs::pr_compare(payload, env)).await,
        "gh:workflows" => Box::pin(github_actions::workflows(payload, env)).await,
        "gh:runs" => Box::pin(github_actions::runs(payload, env)).await,
        "gh:runJobs" => Box::pin(github_actions::run_jobs(payload, env)).await,
        "gh:jobLogs" => Box::pin(github_actions::job_logs(payload, env)).await,
        "gh:jobAnnotations" => Box::pin(github_actions::job_annotations(payload, env)).await,
        "gh:rerunJob" => Box::pin(github_actions::rerun_job(payload, env)).await,
        "gh:runAction" => Box::pin(github_actions::run_action(payload, env)).await,
        "gh:labelGates" => Box::pin(github_actions::label_gates(payload, env)).await,
        "gh:dispatchInfo" => Box::pin(github_actions::dispatch_info(payload, env)).await,
        "gh:templates" => Box::pin(github_actions::templates(payload, env)).await,
        "gh:templatePropose" => Box::pin(github_actions::template_propose(payload, env)).await,
        "gh:templateApply" => Box::pin(github_actions::template_apply(payload, env)).await,
        "gh:readLocalFile" => Box::pin(github_actions::read_local_file(payload, env)).await,
        "gh:prEdit" => Box::pin(github_pr_write::pr_edit(payload, env)).await,
        "gh:prState" => Box::pin(github_pr_write::pr_state(payload, env)).await,
        "gh:prComment" => Box::pin(github_pr_write::pr_comment(payload, env)).await,
        "gh:prEditComment" => Box::pin(github_pr_write::pr_edit_comment(payload, env)).await,
        "gh:prReply" => Box::pin(github_pr_write::pr_reply(payload, env)).await,
        "gh:prResolveThread" => Box::pin(github_pr_write::pr_resolve_thread(payload, env)).await,
        "gh:prReviewComment" => Box::pin(github_pr_write::pr_review_comment(payload, env)).await,
        "gh:prSubmitReview" => Box::pin(github_pr_write::pr_submit_review(payload, env)).await,
        "gh:prReviewers" => Box::pin(github_pr_write::pr_reviewers(payload, env)).await,
        "gh:prAssignees" => Box::pin(github_pr_write::pr_assignees(payload, env)).await,
        "gh:prLabels" => Box::pin(github_pr_write::pr_labels(payload, env)).await,
        "gh:labelCreate" => Box::pin(github_pr_write::label_create(payload, env)).await,
        "gh:prMilestone" => Box::pin(github_pr_write::pr_milestone(payload, env)).await,
        "gh:prCreate" => Box::pin(github_pr_write::pr_create(payload, env)).await,
        "gh:secOverview" => Box::pin(github_security::sec_overview(payload, env)).await,
        "gh:secSetting" => Box::pin(github_security::sec_setting(payload, env)).await,
        "gh:codeScanning" => Box::pin(github_security::code_scanning(payload, env)).await,
        "gh:codeScanningAlert" => {
            Box::pin(github_security::code_scanning_alert(payload, env)).await
        }
        "gh:codeScanningUpdate" => {
            Box::pin(github_security::code_scanning_update(payload, env)).await
        }
        "gh:dependabot" => Box::pin(github_security::dependabot(payload, env)).await,
        "gh:dependabotUpdate" => Box::pin(github_security::dependabot_update(payload, env)).await,
        "gh:dependabotPrs" => Box::pin(github_security::dependabot_prs(payload, env)).await,
        "gh:dependabotCommand" => Box::pin(github_security::dependabot_command(payload, env)).await,
        "gh:repoOverview" => Box::pin(github_security::repo_overview(payload, env)).await,
        "gh:acctProfile" => Box::pin(github_account::acct_profile(payload, env)).await,
        "gh:acctRepos" => Box::pin(github_account::acct_repos(payload, env)).await,
        "gh:acctUpdateProfile" => Box::pin(github_account::acct_update_profile(payload, env)).await,
        "gh:acctEmails" => Box::pin(github_account::acct_emails(payload, env)).await,
        "gh:acctSshKeys" => Box::pin(github_account::acct_ssh_keys(payload, env)).await,
        "gh:acctGpgKeys" => Box::pin(github_account::acct_gpg_keys(payload, env)).await,
        "gh:acctGpgKeyList" => Box::pin(github_account::acct_gpg_key_list(payload, env)).await,
        "gh:adminSecrets" => Box::pin(github_admin::admin_secrets(payload, env)).await,
        "gh:adminSecretUsage" => Box::pin(github_admin::admin_secret_usage(payload, env)).await,
        "gh:adminCreateEnv" => Box::pin(github_admin::admin_create_env(payload, env)).await,
        "gh:adminDeployKeys" => Box::pin(github_admin::admin_deploy_keys(payload, env)).await,
        "gh:adminBranches" => Box::pin(github_admin::admin_branches(payload, env)).await,
        "gh:adminTags" => Box::pin(github_admin::admin_tags(payload, env)).await,
        "gh:adminCommits" => Box::pin(github_admin::admin_commits(payload, env)).await,
        "gh:dispatch" => Box::pin(github_actions::dispatch(payload, env)).await,
        "gh:adminPutSecret" => Box::pin(github_admin::admin_put_secret(payload, env)).await,
        "gh:adminDeleteSecret" => Box::pin(github_admin::admin_delete_secret(payload, env)).await,
        "gh:adminAddDeployKey" => Box::pin(github_admin::admin_add_deploy_key(payload, env)).await,
        "gh:adminDeleteDeployKey" => {
            Box::pin(github_admin::admin_delete_deploy_key(payload, env)).await
        }
        "gh:adminDeleteRepo" => Box::pin(github_admin::admin_delete_repo(payload, env)).await,
        "gh:acctAddSshKey" => Box::pin(github_account::acct_add_ssh_key(payload, env)).await,
        "gh:acctDeleteSshKey" => Box::pin(github_account::acct_delete_ssh_key(payload, env)).await,
        "gh:acctAddGpgKey" => Box::pin(github_account::acct_add_gpg_key(payload, env)).await,
        "gh:acctDeleteGpgKey" => Box::pin(github_account::acct_delete_gpg_key(payload, env)).await,
        "gh:preMerge" => Box::pin(github_merge::pre_merge(payload, env)).await,
        "gh:merge" => Box::pin(github_merge::merge(payload, env)).await,
        "gh:access" => Box::pin(github_access::access(payload, env)).await,
        "gh:prAccessDiagnose" => Box::pin(github_access::pr_access_diagnose(payload, env)).await,
        "gh:cliStatus" => Box::pin(github_cli::cli_status_channel(payload, env)).await,
        "gh:prCli" => Box::pin(github_cli::pr_cli(payload, env)).await,
        "gh:prCreateCli" => Box::pin(github_cli::pr_create_cli(payload, env)).await,
        "git:setIdentity" => Box::pin(git_misc::set_identity(payload, env)).await,
        "git:removeRemote" => Box::pin(git_misc::remove_remote(payload, env)).await,
        "git:changeStats" => Box::pin(git_misc::change_stats(payload, env)).await,
        "git:setRemote" => Box::pin(git_misc::set_remote(payload, env)).await,
        "history:list" => Box::pin(git_misc::history_list(payload, env)).await,
        "history:clear" => Box::pin(git_misc::history_clear(payload, env)).await,
        "providers:connections" => Box::pin(providers::connections(payload, env)).await,
        "providers:connect" => Box::pin(providers::connect(payload, env)).await,
        "providers:repos" => Box::pin(providers::repos(payload, env)).await,
        "providers:remove" => Box::pin(providers::remove(payload, env)).await,
        "notify:feed" => Box::pin(notify::feed(payload, env)).await,
        "notify:page" => Box::pin(notify::page(payload, env)).await,
        "notify:markAllRead" => Box::pin(notify::mark_all_read(payload, env)).await,
        "notify:clear" => Box::pin(notify::clear(payload, env)).await,
        "notify:refresh" => Box::pin(notify::refresh(payload, env)).await,
        "notify:setPrefs" => Box::pin(notify::set_prefs(payload, env)).await,
        "git:worktrees" => Box::pin(worktrees::list(payload, env)).await,
        "git:worktreeAdd" => Box::pin(worktrees::add(payload, env)).await,
        "git:worktreeRemove" => Box::pin(worktrees::remove(payload, env)).await,
        "git:worktreeLock" => Box::pin(worktrees::lock(payload, env)).await,
        "git:worktreePrune" => Box::pin(worktrees::prune(payload, env)).await,
        "git:worktreeSync" => Box::pin(worktrees::sync(payload, env)).await,
        "git:worktreeSetBase" => Box::pin(worktrees::set_base(payload, env)).await,
        "git:worktreeRestoreInfo" => Box::pin(worktrees::restore_info(payload, env)).await,
        "git:checkRemoteChange" => Box::pin(git_misc::check_remote_change(payload, env)).await,
        "git:stashList" => Box::pin(git_read::stash_list(payload, env)).await,
        _ => return None,
    };
    // GitHub rejected the signed-in account's token: drop the session and the saved sign-in.
    let outcome = if channel.starts_with("gh:") || channel.starts_with("session:") {
        github::when_rejected(env, outcome).await
    } else {
        outcome
    };
    match outcome {
        Outcome::Ok(data) => Some(json!({ "ok": true, "data": data })),
        Outcome::Done => Some(json!({ "ok": true })),
        Outcome::Err(e) => Some(json!({ "ok": false, "error": e.to_json() })),
        Outcome::Git(e) => Some(json!({
            "ok": false,
            "error": crate::git::errors::friendly_from_git_error(
                &crate::git::errors::operation_name(channel),
                &e
            )
        })),
        Outcome::Error(v) => Some(json!({ "ok": false, "error": v })),
    }
}

/// Ends every integrated terminal's shell (the app is closing).
pub fn dispose_terminals() {
    terminal::dispose_all();
}
