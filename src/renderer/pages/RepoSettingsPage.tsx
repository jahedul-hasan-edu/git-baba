import { useState, type ReactNode } from "react";
import type { GhRepoContext } from "../../shared/github";
import type { RemoteInfo } from "../../shared/types";
import { ConfirmDialog } from "../components/ui/ConfirmDialog";
import { RemoteChangeDialog } from "../dialogs/RemoteChangeDialog";
import { useAsync } from "../hooks/useAsync";
import { call } from "../services/api";
import { useApp } from "../state/AppState";
import { Icon } from "../components/ui/Icon";

const OTHERS_TEXT = {
  account: "Account",
  ssh: "SSH key",
  app: "GitHub App",
} as const;
const fileOf = (p?: string) => (p ? p.split(/[\\/]/).pop() : undefined);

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
                  onClick={() =>
                    setPendingRemote({
                      name: r.name,
                      url: r.pushUrl.includes("[REDACTED]") ? "" : r.pushUrl,
                    })
                  }
                >
                  Change
                </button>
                {r.name !== "origin" && (
                  <button
                    className="gs-x"
                    onClick={() => setConfirm({ remote: r.name })}
                    title={`Remove ${r.name}`}
                  >
                    <Icon name="close" size={14} />
                  </button>
                )}
              </div>
            ))}
            {remotes.data?.length === 0 && (
              <div className="gs-line muted small">No remotes yet.</div>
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
            bump();
          }}
        />
      )}
      {confirm && (
        <ConfirmDialog
          title="Remove remote"
          explanation={
            <>
              Stops using <strong>{confirm.remote}</strong> here. Nothing on the
              server is deleted.
            </>
          }
          impact="You can add it again any time."
          confirmLabel="Remove remote"
          working={`Removing ${confirm.remote}`}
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
