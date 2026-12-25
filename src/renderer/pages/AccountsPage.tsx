import { useCallback, useEffect, useState } from "react";
import type { SessionStatus } from "../../shared/github";
import type { AccountsState, AccountSummary } from "../../shared/types";
import { accountLabel, accountStatus } from "../components/AccountSwitcher";
import { Avatar } from "../components/ui/Avatar";
import {
  AddAccountDialog,
  type SignInMethod,
} from "../dialogs/AddAccountDialog";
import { ConfirmDialog } from "../components/ui/ConfirmDialog";
import { SignOutDialog } from "../dialogs/SignOutDialog";
import { call } from "../services/api";
import { shortDate } from "../services/format";
import { useApp } from "../state/AppState";
import { Button } from "../components/ui/Button";
import { Menu, MenuItem, MenuSep } from "../components/ui/Menu";
import { EmptyState } from "../components/ui/EmptyState";
import { Icon } from "../components/ui/Icon";

/**
 * Accounts known to Git Baba, one compact row each: status at a glance (signed in / remembered / SSH only /
 * needs sign-in), and the actions that apply — sign in or upgrade, make default, forget the token, remove.
 */
export function AccountsPage() {
  const { accounts, repos, setAccounts, showError, toast, refreshSession, session } =
    useApp();
  const [dialog, setDialog] = useState<{
    account?: AccountSummary;
    initial?: SignInMethod;
  } | null>(null);
  const [removing, setRemoving] = useState<AccountSummary | null>(null);
  const [sessions, setSessions] = useState<
    Record<string, SessionStatus | null>
  >({});
  const [busyId, setBusyId] = useState<string | null>(null);
  const [menu, setMenu] = useState<string | null>(null);
  const list = accounts?.accounts ?? [];

  const loadSessions = useCallback(async () => {
    const entries = await Promise.all(
      list.map(
        async (a) =>
          [
            a.id,
            await call("session:status", { accountId: a.id }).catch(() => null),
          ] as const,
      ),
    );
    setSessions(Object.fromEntries(entries));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [accounts]);
  useEffect(() => {
    void loadSessions();
  }, [loadSessions]);
  useEffect(() => {
    if (!menu) return;
    const close = (e: MouseEvent) =>
      !(e.target as HTMLElement).closest?.(".ax-more") && setMenu(null);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setMenu(null);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", esc);
    };
  }, [menu]);

  const act = async (fn: () => Promise<AccountsState>, msg: string) => {
    try {
      setAccounts(await fn());
      await refreshSession().catch(() => undefined);
      toast(msg);
    } catch (err) {
      showError(err);
    }
  };

  const quickSignIn = async (a: AccountSummary) => {
    setBusyId(a.id);
    try {
      await call("session:signIn", {
        credential: { accountId: a.id, useRemembered: true },
      });
      setAccounts(await call("accounts:list"));
      await refreshSession();
      toast(`Signed in as ${a.login}`);
    } catch (err) {
      showError(err);
    } finally {
      setBusyId(null);
    }
  };

  // Signing out asks which account (preselected here) and takes it out of the account menu.
  const [signingOut, setSigningOut] = useState<string | null>(null);
  const signOut = (a: AccountSummary) => setSigningOut(a.id);

  return (
    <div className="ax-accounts">
      {signingOut && (
        <SignOutDialog
          initial={signingOut}
          onClose={() => {
            setSigningOut(null);
            void loadSessions();
          }}
        />
      )}
      <div className="ax-acc-head">
        <div className="grow small muted">
          The <strong>default</strong> account is used for new clones, new
          repositories and GitHub pages. Existing repositories keep their own
          remote and credentials — and work without any account.
        </div>
        {/* While signed in, accounts are added from the avatar menu; here only when nobody is signed in. */}
        {!session?.active && (
          <button className="btn primary sm" onClick={() => setDialog({})}>
            <Icon name="plus" size={14} /> Add account
          </button>
        )}
      </div>

      {list.length === 0 && (
        <EmptyState
          icon={<Icon name="user" />}
          action={
            <div className="row">
              <Button
                variant="main"
                onClick={() => setDialog({ initial: "browser" })}
              >
                Sign in with browser
              </Button>
              <Button onClick={() => setDialog({})}>Other ways…</Button>
            </div>
          }
        >
          No GitHub account yet. Your repositories already work without one.
        </EmptyState>
      )}

      <div className="ax-acc-list">
        {list.map((a) => {
          const signedIn = !!sessions[a.id]?.active;
          const s = accountStatus(a, signedIn);
          const used = repos.filter((r) => r.account?.id === a.id);
          const host = a.apiBaseUrl
            ? a.apiBaseUrl
                .replace(/^https:\/\//, "")
                .replace(/\/api\/v3\/?$/, "")
            : null;
          return (
            <div
              key={a.id}
              className={`ax-acc-row ${a.active ? "active" : ""}`}
            >
              <span className="ax-av-wrap">
                <Avatar name={a.login} size={28} />
                <span className={`ax-dot ${s.tone}`} />
              </span>
              <div className="ax-acc-main">
                <div className="ax-acc-title">
                  <strong>{a.login}</strong>
                  {a.name && <span className="muted">{a.name}</span>}
                  {a.active && <span className="badge ok">default</span>}
                  <span className={`ax-chip ${s.tone}`} title={s.title}>
                    {s.label}
                  </span>
                </div>
                <div className="ax-acc-meta">
                  <span>{accountLabel(a)}</span>
                  {host && <span>{host}</span>}
                  <span title={used.map((r) => r.name).join(", ")}>
                    {used.length} repo{used.length === 1 ? "" : "s"}
                  </span>
                  <span>
                    {a.method === "browser"
                      ? "via browser"
                      : a.method === "ssh"
                        ? "via SSH key"
                        : "via token"}
                  </span>
                  {a.lastVerifiedAt && (
                    <span>verified {shortDate(a.lastVerifiedAt)}</span>
                  )}
                </div>
              </div>
              <div className="ax-acc-actions">
                {signedIn ? (
                  <button className="btn ghost sm" onClick={() => signOut(a)}>
                    Sign out
                  </button>
                ) : a.remembered ? (
                  <Button
                    size="sm"
                    busy={busyId === a.id}
                    onClick={() => quickSignIn(a)}
                  >
                    Sign in
                  </Button>
                ) : (
                  <button
                    className={`btn sm ${a.method === "ssh" ? "primary" : ""}`}
                    onClick={() => setDialog({ account: a })}
                    title={
                      a.method === "ssh"
                        ? "Add a browser sign-in or token for PRs, Actions and profile"
                        : undefined
                    }
                  >
                    {a.method === "ssh" ? <><Icon name="up" size={14} /> Upgrade</> : "Sign in…"}
                  </button>
                )}
                {!a.active && (
                  <button
                    className="btn ghost sm"
                    onClick={() =>
                      act(
                        () => call("accounts:setActive", { accountId: a.id }),
                        `${a.login} is now the default account`,
                      )
                    }
                  >
                    Make default
                  </button>
                )}
                <div className="pop-anchor ax-more">
                  <button
                    className={`btn ghost sm ${menu === a.id ? "nav-active" : ""}`}
                    aria-label={`More actions for ${a.login}`}
                    aria-expanded={menu === a.id}
                    onClick={() => setMenu((m) => (m === a.id ? null : a.id))}
                  >
                    <Icon name="more" size={14} />
                  </button>
                  {menu === a.id && (
                    <Menu
                      label={`Actions for ${a.login}`}
                      onClick={() => setMenu(null)}
                    >
                      <MenuItem
                        icon={<Icon name="globe" />}
                        onClick={() =>
                          setDialog({ account: a, initial: "browser" })
                        }
                      >
                        Sign in again with browser
                      </MenuItem>
                      <MenuItem
                        icon={<Icon name="token" />}
                        onClick={() =>
                          setDialog({ account: a, initial: "pat" })
                        }
                      >
                        Use a new token
                      </MenuItem>
                      {a.remembered && (
                        <MenuItem
                          icon={<Icon name="eye-off" />}
                          onClick={() =>
                            act(
                              () =>
                                call("accounts:forgetCredential", {
                                  accountId: a.id,
                                }),
                              `Credential of ${a.login} forgotten`,
                            )
                          }
                        >
                          Forget remembered token
                        </MenuItem>
                      )}
                      <MenuSep />
                      <MenuItem
                        icon={<Icon name="close" />}
                        danger
                        onClick={() => setRemoving(a)}
                      >
                        Remove account…
                      </MenuItem>
                    </Menu>
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </div>

      {dialog && (
        <AddAccountDialog
          account={dialog.account}
          initial={dialog.initial}
          onClose={() => {
            setDialog(null);
            void loadSessions();
          }}
        />
      )}
      {removing && (
        <ConfirmDialog
          title="Remove GitHub account"
          explanation={
            <>
              Removes <strong>{removing.login}</strong> from Git Baba
              {removing.remembered
                ? " and deletes its remembered credential"
                : ""}
              .
            </>
          }
          impact="Repositories, their folders, remotes and Git credentials are not changed. Repositories associated with this account simply show no account until you choose another."
          affected={repos
            .filter((r) => r.account?.id === removing.id)
            .map((r) => r.name)}
          confirmLabel="Remove account"
          working={`Removing ${removing.login}`}
          onCancel={() => setRemoving(null)}
          onConfirm={async () => {
            await act(
              () =>
                call("accounts:remove", {
                  accountId: removing.id,
                  confirmed: true,
                }),
              `${removing.login} removed`,
            );
            setRemoving(null);
          }}
        />
      )}
    </div>
  );
}
