import { useState, type ReactNode } from "react";
import type { GhRepoContext } from "../../../shared/github";
import { SecureActionDialog } from "../../components/github/SecureActionDialog";
import { Modal } from "../../components/ui/Modal";
import { RemoveRepoDialog } from "../../dialogs/RepoActionDialogs";
import { call } from "../../services/api";
import { useApp } from "../../state/AppState";
import { Switch } from "../../components/ui/Switch";
import { Badge } from "../../components/ui/Badge";
import { Icon } from "../../components/ui/Icon";

type Step = "idle" | "github" | "local";

/**
 * Removing a repository, layer by layer: from Git Baba (always), the local folder (to the Recycle Bin /
 * Trash — recoverable) and the repository on GitHub (admins only, behind re-authentication and its typed
 * name). GitHub goes first; the local part then verifies access exactly like the plain remove.
 */
export function DangerZone({ ctx }: { ctx: GhRepoContext | null }) {
  const { activeRepo, selectRepo, toast, bump } = useApp();
  const repo = activeRepo!;
  const [folder, setFolder] = useState(false);
  const [remote, setRemote] = useState(false);
  const [step, setStep] = useState<Step>("idle");
  const full = ctx ? `${ctx.owner}/${ctx.name}` : (repo.identity ?? "");
  const canDeleteRemote = !!ctx?.permissions.canAdmin;

  const start = () => setStep(remote && canDeleteRemote ? "github" : "local");

  const [open, setOpen] = useState(false);

  return (
    <>
      <div className="gs-danger">
        <div className="grow">
          <strong>Remove repository</strong>
          <span>
            Remove from Git Baba, and optionally delete the folder or the GitHub
            repo.
          </span>
        </div>
        <button className="btn danger" onClick={() => setOpen(true)}>
          Remove…
        </button>
      </div>
      {open && (
        <Modal
          title="Remove repository"
          icon={<Icon name="trash" />}
          size="sm"
          onClose={() => setOpen(false)}
        >
          <div className="dz">
            <Layer
              icon={<Icon name="pin" />}
              title="Remove from Git Baba"
              sub="Sidebar entry and saved credentials"
              on
              locked
            />
            {repo.exists && (
              <Layer
                icon={<Icon name="trash" />}
                title="Move the folder to the Recycle Bin"
                sub={repo.path}
                mono
                on={folder}
                onToggle={() => setFolder((v) => !v)}
              />
            )}
            {repo.github && (
              <Layer
                icon={<Icon name="cloud" />}
                title={`Delete ${full || "the repository"} on GitHub`}
                sub={
                  canDeleteRemote
                    ? "Code, issues, PRs, Actions — for everyone"
                    : ctx
                      ? `Needs admin — you are ${ctx.permissions.level.toLowerCase()}`
                      : "Sign in to check your permission"
                }
                on={remote && canDeleteRemote}
                disabled={!canDeleteRemote}
                danger
                onToggle={() => setRemote((v) => !v)}
              />
            )}

            <div className="dz-foot">
              <span className="grow" />
              <button className="btn cancel" onClick={() => setOpen(false)}>
                Cancel
              </button>
              <button
                className="btn danger solid"
                onClick={() => {
                  setOpen(false);
                  start();
                }}
              >
                {remote && canDeleteRemote ? "Delete…" : "Remove…"}
              </button>
            </div>
          </div>
        </Modal>
      )}

      {step === "github" && ctx && (
        <SecureActionDialog
          title={`Delete ${full}`}
          icon={<Icon name="trash" />}
          danger
          confirmLabel="Delete on GitHub"
          working={`Deleting ${full}`}
          repoId={repo.id}
          needs="admin access and the “delete_repo” scope (classic) or “Administration: write” (fine-grained)"
          typeToConfirm={full}
          impact={
            <>
              Cannot be undone from Git Baba. Open pull requests close; deploy
              keys and webhooks stop.
              {ctx.isPrivate ? " Private: no forks keep a copy." : ""}
            </>
          }
          onClose={() => setStep((s) => (s === "github" ? "idle" : s))}
          onConfirm={async (auth) => {
            await call("gh:adminDeleteRepo", {
              repoId: repo.id,
              typedName: full,
              auth,
              confirmed: true,
            });
            toast(`${full} deleted on GitHub`);
            setStep("local");
          }}
        >
          <div className="pu-chips">
            <span className="pu-chip">
              {ctx.isPrivate ? <><Icon name="lock" size={14} /> private</> : <><Icon name="globe" size={14} /> public</>}
            </span>
            <span className="pu-chip"><Icon name="branch" size={14} /> {ctx.defaultBranch}</span>
            <span className="pu-chip ok">
              <Icon name="crown" size={14} /> {ctx.permissions.level.toLowerCase()}
            </span>
          </div>
        </SecureActionDialog>
      )}
      {step === "local" && (
        <RemoveRepoDialog
          repo={repo}
          deleteFolder={folder}
          onClose={() => {
            setStep("idle");
            bump();
          }}
          onRemoved={(_missing, trashed) => {
            toast(
              trashed
                ? `${repo.name} removed and its folder moved to the Recycle Bin`
                : `${repo.name} removed from Git Baba`,
              "info",
            );
            selectRepo(null);
            bump();
          }}
        />
      )}
    </>
  );
}

function Layer({
  icon,
  title,
  sub,
  on,
  locked,
  disabled,
  danger,
  mono,
  onToggle,
}: {
  icon: ReactNode;
  title: string;
  sub: string;
  on: boolean;
  locked?: boolean;
  disabled?: boolean;
  danger?: boolean;
  mono?: boolean;
  onToggle?: () => void;
}) {
  return (
    <label
      className={`dz-layer ${on ? "on" : ""} ${danger ? "danger" : ""} ${locked || disabled ? "off" : ""}`}
    >
      <span className="dz-ico">{icon}</span>
      <span className="grow" style={{ minWidth: 0 }}>
        <span className="dz-title">{title}</span>
        <span className={`dz-sub ellipsis ${mono ? "mono" : ""}`} title={sub}>
          {sub}
        </span>
      </span>
      {locked ? (
        <Badge>always</Badge>
      ) : (
        <Switch
          tone={danger ? "danger" : "warn"}
          checked={on}
          disabled={disabled}
          onChange={onToggle}
        />
      )}
    </label>
  );
}
