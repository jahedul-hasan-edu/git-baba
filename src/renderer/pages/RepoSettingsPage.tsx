import { useState, type ReactNode } from "react";
import type { GhRepoContext } from "../../shared/github";
import type { RemoteInfo } from "../../shared/types";
import { ConfirmDialog } from "../dialogs/ConfirmDialog";
import { RemoteChangeDialog } from "../dialogs/RemoteChangeDialog";
import { useAsync } from "../hooks/useAsync";
import { call } from "../services/api";
import { useApp } from "../state/AppState";

const OTHERS_TEXT = {
  account: "Account",
  ssh: "SSH key",
  app: "GitHub App",
} as const;
const fileOf = (p?: string) => (p ? p.split(/[\/]/).pop() : undefined);

/**
 * General: an at-a-glance, read-only view of who this repository commits and pushes as, with the remotes
 * (origin changes are checked before they are saved) and removing the repository from the app.
 * Credentials, the GitHub App and signing are chosen under Security & access.
 */
export function RepoSettingsPage({
  onManageAccess,
  ctx = null,
}: {
  onManageAccess?: () => void;
  ctx?: GhRepoContext | null;
}) {
  const { activeRepo, revision, bump, showError, toast } = useApp();
  const repo = activeRepo!;
  const repoId = repo.id;
  const remotes = useAsync(
    () =>
      repo.exists
        ? call("git:remotes", { repoId })
        : Promise.resolve([] as RemoteInfo[]),
    [repoId, revision],
  );
  const [remoteName, setRemoteName] = useState("origin");
  const [remoteUrl, setRemoteUrl] = useState("");
  const [editing, setEditing] = useState(false);
  const [pendingRemote, setPendingRemote] = useState<{
    name: string;
    url: string;
  } | null>(null);
  const [confirm, setConfirm] = useState<{ remote: string } | null>(null);

  const copy = (text: string, what: string) =>
    call("app:copyText", { text })
      .then(() => toast(`${what} copied`))
      .catch(showError);

  const si = repo.settings.signIn;
  const othersSub = !si
    ? undefined
    : si.others === "ssh"
      ? fileOf(repo.settings.sshKeyPath)
      : si.others === "app"
        ? si.appId
          ? `App ${si.appId}`
          : undefined
        : repo.account?.login;

  return (
    <div className="page general gs">
      {repo.exists && (
        <>
          <Group title="Repository">
            <Line
              k="Account"
              v={
                repo.account?.login ?? <span className="muted">Not linked</span>
              }
              end={
                ctx && (
                  <span className="gs-pill accent">
                    {cap(ctx.permissions.level)}
                  </span>
                )
              }
            />
            <Line
              k="Repository"
              v={repo.identity ?? <span className="muted">Local only</span>}
              end={
                ctx && (
                  <span className="gs-meta">
                    {ctx.isPrivate ? "Private" : "Public"}
                  </span>
                )
              }
            />
            <Line
              k="Folder"
              v={
                <span
                  className="mono ellipsis gs-copy"
                  title="Click to copy"
                  onClick={() => void copy(repo.path, "Folder path")}
                >
                  {repo.path}
                </span>
              }
              end={
                <button
                  className="gs-link"
                  onClick={() =>
                    void call("graph:reveal", { repoId, path: "" }).catch(
                      showError,
                    )
                  }
                >
                  Reveal
                </button>
              }
            />
          </Group>

          <Group title="Access">
            <Line
              k="Commit auth"
              v={
                si ? (
                  si.commit === "gpg" ? (
                    "GPG"
                  ) : (
                    "Account"
                  )
                ) : (
                  <span className="muted">Not set</span>
                )
              }
              end={
                onManageAccess && (
                  <button className="gs-link" onClick={onManageAccess}>
                    Manage
                  </button>
                )
              }
            />
            <Line
              k="Push · pull"
              v={
                si ? (
                  <>
                    {OTHERS_TEXT[si.others]}
                    {othersSub && (
                      <span className="gs-meta mono"> · {othersSub}</span>
                    )}
                  </>
                ) : (
                  <span className="muted">Not set</span>
                )
              }
              end={
                onManageAccess && (
                  <button className="gs-link" onClick={onManageAccess}>
                    Manage
                  </button>
                )
              }
            />
          </Group>

          <Group
            title="Remotes"
            action={
              !editing && (
                <button
                  className="gs-link"
                  onClick={() => {
                    setEditing(true);
                    setRemoteName(
                      (remotes.data ?? []).some((r) => r.name === "origin")
                        ? "upstream"
                        : "origin",
                    );
                    setRemoteUrl("");
                  }}
                >
                  + Add remote
                </button>
              )
            }
          >
            {(remotes.data ?? []).map((r) => (
              <div key={r.name} className="gs-line">
                <span className="gs-k gs-remote-name">
                  {r.name} <span className="gs-tag">{r.protocol}</span>
                </span>
                <span className="gs-v mono ellipsis" title={r.pushUrl}>
                  {r.pushUrl}
                  {r.hasEmbeddedCredentials && (
                    <span className="badge danger" style={{ marginLeft: 8 }}>
                      credentials in URL!
                    </span>
                  )}
                </span>
                <button
                  className="gs-link"
                  onClick={() => {
                    setEditing(true);
                    setRemoteName(r.name);
                    setRemoteUrl(
                      r.pushUrl.includes("[REDACTED]") ? "" : r.pushUrl,
                    );
                  }}
                >
                  Change
                </button>
                {r.name !== "origin" && (
                  <button
                    className="gs-x"
                    onClick={() => setConfirm({ remote: r.name })}
                    title={`Remove ${r.name}`}
                  >
                    ✕
                  </button>
                )}
              </div>
            ))}
            {remotes.data?.length === 0 && !editing && (
              <div className="gs-line muted small">No remotes yet.</div>
            )}
            {editing && (
              <div className="gs-line gs-edit">
                <input
                  style={{ width: 120 }}
                  value={remoteName}
                  onChange={(e) => setRemoteName(e.target.value)}
                  placeholder="origin"
                  spellCheck={false}
                />
                <input
                  className="grow"
                  value={remoteUrl}
                  onChange={(e) => setRemoteUrl(e.target.value)}
                  placeholder="https://… or git@…"
                  spellCheck={false}
                  autoFocus
                />
                <button
                  className="gs-ib primary"
                  disabled={!remoteName.trim() || !remoteUrl.trim()}
                  title={(remotes.data ?? []).some((r) => r.name === remoteName.trim()) ? "Check & change" : "Check & add"}
                  aria-label={(remotes.data ?? []).some((r) => r.name === remoteName.trim()) ? "Check & change" : "Check & add"}
                  onClick={() =>
                    setPendingRemote({
                      name: remoteName.trim(),
                      url: remoteUrl.trim(),
                    })
                  }
                >
                  <svg width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden><path d="M3 8.5l3.2 3L13 4.5" /></svg>
                </button>
                <button
                  className="gs-ib"
                  onClick={() => setEditing(false)}
                  title="Cancel"
                  aria-label="Cancel"
                >
                  <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden><path d="M4 4l8 8M12 4l-8 8" /></svg>
                </button>
              </div>
            )}
          </Group>
        </>
      )}

      {pendingRemote && (
        <RemoteChangeDialog
          repoId={repoId}
          name={pendingRemote.name}
          url={pendingRemote.url}
          onClose={() => setPendingRemote(null)}
          onSaved={() => {
            setPendingRemote(null);
            setEditing(false);
            setRemoteUrl("");
            bump();
          }}
        />
      )}
      {confirm && (
        <ConfirmDialog
          title="Remove Remote"
          explanation={
            <>
              Stops using <strong>{confirm.remote}</strong> here. Nothing on the
              server is deleted.
            </>
          }
          impact="You can add it again any time."
          confirmLabel="Remove remote"
          onCancel={() => setConfirm(null)}
          onConfirm={async () => {
            try {
              await call("git:removeRemote", {
                repoId,
                name: confirm.remote,
                confirmed: true,
              });
              toast(`Remote ${confirm.remote} removed`);
            } catch (err) {
              showError(err);
            }
            setConfirm(null);
            bump();
          }}
        />
      )}
    </div>
  );
}

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).toLowerCase();

function Group({
  title,
  action,
  children,
}: {
  title: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="gs-group">
      <header className="gs-head">
        <span>{title}</span>
        {action}
      </header>
      <div className="gs-box">{children}</div>
    </section>
  );
}

function Line({ k, v, end }: { k: string; v: ReactNode; end?: ReactNode }) {
  return (
    <div className="gs-line">
      <span className="gs-k">{k}</span>
      <span className="gs-v ellipsis">{v}</span>
      {end}
    </div>
  );
}
