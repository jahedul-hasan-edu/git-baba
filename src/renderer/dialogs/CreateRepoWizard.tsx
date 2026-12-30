import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { AccountCredentialInput, CreateRepoState, DirectorySelection, FriendlyError, RepoSummary } from '../../shared/types';
import { AccountCredentialFields } from '../components/AccountCredentialFields';
import { ErrorPanel } from '../components/ErrorPanel';
import { Modal } from '../components/ui/Modal';
import { WorkflowSteps } from '../components/WorkflowSteps';
import { call, onProgress, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';
import { AddAccountDialog } from './AddAccountDialog';

import { Select } from '../components/Select';
import { githubHost } from '../hooks/useAllAccounts';
import { SignInAs, signInReady, type SignInDraft } from '../components/SignInAs';
import { Notice } from '../components/ui/Notice';
import { Button } from '../components/ui/Button';
import { Segmented } from '../components/ui/Segmented';
import { Icon } from '../components/ui/Icon';

type Stage = 'info' | 'summary' | 'workflow';
const LOCAL = '__local';
const ADD = '__add';

/**
 * Create Repository: information → summary → authenticate (at the point of creation) →
 * state-machine progress with retry / fix / cancel for each step.
 */
export function CreateRepoWizard({ onClose, onCreated, from }: { onClose: () => void; onCreated: (r: RepoSummary) => void; /** Preselect: `gh:<id>` or 'local'. */ from?: string }) {
  const { accounts, activeAccount, repos, bump, toast, refreshRepos } = useApp();
  // How each action signs in on the new repository; applied once it exists.
  // "Sign in as" for the new repository: saved once it exists, so no action asks again.
  const [signIn, setSignIn] = useState<SignInDraft>({ commit: 'account', others: 'account' });

  const [stage, setStage] = useState<Stage>('info');
  const [folder, setFolder] = useState<DirectorySelection | null>(null);
  const [subfolder, setSubfolder] = useState('');
  const [localOnly, setLocalOnly] = useState(from === 'local' || !accounts?.accounts.length);
  const [accountId, setAccountId] = useState<string | null>(from?.startsWith('gh:') ? from.slice(3) : (activeAccount?.id ?? accounts?.accounts[0]?.id ?? null));
  const [name, setName] = useState('');
  const [owner, setOwner] = useState('');
  const [visibility, setVisibility] = useState<'private' | 'public'>('private');
  const [description, setDescription] = useState('');
  const [error, setError] = useState<FriendlyError | null>(null);
  const [state, setState] = useState<CreateRepoState | null>(null);
  const [credential, setCredential] = useState<AccountCredentialInput | null>(null);
  const [credKey, setCredKey] = useState(0);
  const [busy, setBusy] = useState(false);
  /** Created: its sign-in is saved and the repository list is read again. */
  const [settling, setSettling] = useState(false);
  const [addingAccount, setAddingAccount] = useState(false);
  const onCred = useCallback((c: AccountCredentialInput | null) => setCredential(c), []);

  const account = accounts?.accounts.find((a) => a.id === accountId) ?? null;
  const byHost = useMemo(() => {
    const g: Record<string, NonNullable<typeof accounts>['accounts']> = {};
    for (const a of accounts?.accounts ?? []) (g[githubHost(a)] ??= []).push(a);
    return g;
  }, [accounts]);
  /** The sign-in this create uses: the remembered one, or the one entered above (then remembered, so never asked again). */
  const upfront: AccountCredentialInput | null = !account ? null : account.remembered ? { accountId: account.id, useRemembered: true } : credential?.accountId === account.id ? credential : null;
  const owners = useMemo(() => (account ? [account.login, ...account.orgs] : []), [account]);

  useEffect(() => {
    if (account && !owners.includes(owner)) setOwner(account.login);
  }, [account, owners, owner]);

  // Live step updates pushed from the main process.
  useEffect(
    () =>
      onProgress((e) => {
        if (e.kind === 'create') setState((cur) => (cur && cur.workflowId === e.state.workflowId ? e.state : cur));
      }),
    [],
  );

  useEffect(() => {
    if (state?.phase !== 'done' || !state.repoId) return;
    const repoId = state.repoId;
    const apply = async () => {
      if (state.summary.localOnly) return;
      // The chosen sign-in for each action, saved as the repository's own (Security & Access shows and changes it).
      try {
        if (signIn.others === 'ssh' && signIn.sshPub) await call('ssh:useForRepo', { repoId, pubPath: signIn.sshPub });
        await call('repo:updateSettings', { repoId, settings: { signIn: { commit: signIn.commit, others: signIn.others, appKeyPath: signIn.others === 'app' ? signIn.appKeyPath : undefined, appId: signIn.others === 'app' ? signIn.appId : undefined } } });
      } catch (err) {
        toast(`Sign-in settings not saved: ${toFriendly(err).message}`, 'warning');
      }
    };
    setSettling(true);
    void apply()
      .then(() => refreshRepos())
      .then(() => bump())
      .finally(() => setSettling(false));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state?.phase, state?.repoId]);

  const pickFolder = async () => {
    try {
      const p = await call('dialog:pickDirectory', { purpose: 'create' });
      if (p) {
        setFolder(p);
        if (!name) setName(p.path.split(/[\\/]/).pop() ?? '');
      }
    } catch (err) {
      setError(toFriendly(err));
    }
  };

  const localPath = folder ? (subfolder ? `${folder.path}${folder.path.endsWith('\\') || folder.path.endsWith('/') ? '' : '\\'}${subfolder}` : folder.path) : '';
  const nameValid = /^[A-Za-z0-9._-]{1,100}$/.test(name) && !name.endsWith('.git');
  const infoComplete = !!folder && nameValid && (localOnly || (!!account && !!owner && !!upfront && signInReady(signIn)));

  const start = async () => {
    if (!folder) return;
    setBusy(true);
    setError(null);
    try {
      const s = await call('create:start', {
        input: { selectionId: folder.selectionId, folderName: subfolder.trim() || undefined, accountId: localOnly ? null : accountId, name, owner: localOnly ? '' : owner, visibility, description: description.trim() || undefined, localOnly },
      });
      setFolder(null); // selection ids are single use
      setStage('workflow');
      // Signed in up front: continue straight away; the form below only shows if that sign-in fails.
      if (s.phase === 'awaiting-auth' && upfront) {
        setState({ ...s, phase: 'running' });
        try {
          setState(await call('create:authenticate', { workflowId: s.workflowId, credential: upfront }));
        } catch (err) {
          setState(s);
          setError(toFriendly(err));
        }
      } else setState(s);
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      setBusy(false);
    }
  };

  const wf = async (fn: () => Promise<CreateRepoState>) => {
    setBusy(true);
    setError(null);
    try {
      setState(await fn());
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      setBusy(false);
    }
  };

  const authenticate = () =>
    wf(async () => {
      const s = await call('create:authenticate', { workflowId: state!.workflowId, credential: credential! });
      setCredKey((k) => k + 1); // the typed token is cleared from the form after each attempt
      return s;
    });

  const finish = () => {
    const r = state?.repoId ? repos.find((x) => x.id === state.repoId) : null;
    if (r) {
      onCreated(r);
      if (state?.publishedBranch) toast(`Created ${r.name} · ${state.publishedBranch} published`);
      else toast(state?.summary.localOnly ? `${r.name} is ready. Review its files in Changes and make the first commit.` : `${r.name} is ready.`);
    }
    onClose();
  };

  // Finished: open the repository with a snackbar, no result window. Waits until the list has it.
  const finished = useRef(false);
  useEffect(() => {
    if (finished.current || state?.phase !== 'done') return;
    if (state.repoId && !repos.some((x) => x.id === state.repoId)) return;
    finished.current = true;
    finish();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state?.phase, state?.repoId, repos]);

  const cancelWorkflow = async () => {
    if (state && state.phase !== 'done' && state.phase !== 'cancelled') {
      try {
        setState(await call('create:cancel', { workflowId: state.workflowId }));
        if (state.repoId) bump(); // it is in the list already: only its publish was left
        return;
      } catch {
        // workflow already gone
      }
    }
    onClose();
  };

  // ------------------------------------------------------------------

  if (stage === 'info' || stage === 'summary') {
    return (
      <Modal
        title="Create repository"
        size="md"
        onClose={onClose}
        dirty={!!(name || description)}
        busy={busy}
        working={`Creating ${name}`}
        footer={
          <>
            <span className="spacer" />
            <button className="btn cancel" onClick={onClose} disabled={busy}>
              Cancel
            </button>
            <Button variant="main" busy={busy} disabled={!infoComplete} onClick={start}>
              Create
            </Button>
          </>
        }
      >
        <div className="repo-modal">
          {error && <ErrorPanel error={error} />}
          {/* Where it lives: one account of any provider, or this computer only. Its sign-in is set up once, right here. */}
          <div className="field">
            <label>Create on</label>
            <Select
              kind="account"
              value={localOnly ? LOCAL : (accountId ?? '')}
              onChange={(e) => {
                const v = e.target.value;
                if (v === ADD) return setAddingAccount(true);
                if (v === LOCAL) return setLocalOnly(true);
                setLocalOnly(false);
                setAccountId(v);
              }}
              aria-label="Create on"
            >
              {Object.entries(byHost).map(([host, list]) => (
                <optgroup key={host} label={`GitHub · ${host}`}>
                  {list.map((a) => (
                    <option key={a.id} value={a.id} data-desc={a.remembered ? 'Signed in' : 'Sign in once'}>
                      {a.login}
                    </option>
                  ))}
                </optgroup>
              ))}
              <optgroup label="This computer">
                <option value={LOCAL} data-icon="laptop">
                  Local only
                </option>
              </optgroup>
              <option value={ADD} data-icon="plus">
                Add account…
              </option>
            </Select>
          </div>
          {!localOnly && account && !account.remembered && (
            <div className="field">
              <label>Sign in · {account.login}</label>
              <AccountCredentialFields key={`${account.id}-${credKey}`} account={account} encryptionAvailable={!!accounts?.encryptionAvailable} purpose="create this repository" onChange={onCred} />
            </div>
          )}

          <div className="field">
            <label>Name</label>
            <input className={`cr-name ${name && !nameValid ? 'bad' : ''}`} value={name} onChange={(e) => setName(e.target.value)} placeholder="my-project" spellCheck={false} autoFocus />
            {name && !nameValid && <span className="field-hint">Letters, numbers, . - _ only.</span>}
          </div>

          {!localOnly && (
            <div className="cr-row">
              <div className="field grow">
                <label>Owner</label>
                {accounts?.accounts.length ? (
                  <div className="row" style={{ gap: 6 }}>
                    <Select kind="account" value={owner} onChange={(e) => setOwner(e.target.value)} disabled={!account} aria-label="Owner">
                      {owners.map((o) => (
                        <option key={o} value={o}>
                          {o}
                        </option>
                      ))}
                    </Select>
                  </div>
                ) : (
                  <button className="btn" onClick={() => setAddingAccount(true)}>
                    <Icon name="plus" size={14} /> Add GitHub account
                  </button>
                )}
              </div>
              <div className="field">
                <label>Visibility</label>
                <Segmented
                  label="Visibility"
                  value={visibility}
                  onChange={setVisibility}
                  options={[
                    { value: 'private', label: <><Icon name="lock" size={14} /> Private</> },
                    { value: 'public', label: <><Icon name="globe" size={14} /> Public</> },
                  ]}
                />
              </div>
            </div>
          )}

          {!localOnly && account && (
            <div className="field">
              <label>Sign in as</label>
              <SignInAs value={signIn} onChange={setSignIn} account={account.login} />
            </div>
          )}

          <div className="field">
            <label>Save to</label>
            <div className="clone-dest">
              <span className="clone-dest-ico" aria-hidden>
                <Icon name="folder" size={14} />
              </span>
              <button className="clone-dest-pick mono ellipsis" onClick={pickFolder} title="Choose folder">
                {folder?.path ?? 'Choose a folder…'}
              </button>
              <span className="clone-dest-sep">/</span>
              <input
                className="clone-dest-folder mono"
                value={subfolder}
                onChange={(e) => setSubfolder(e.target.value)}
                placeholder="(same folder)"
                spellCheck={false}
                style={{ width: `${Math.min(28, Math.max(13, subfolder.length + 2))}ch` }}
              />
            </div>
          </div>

          {!localOnly && (
            <div className="field">
              <label>
                Description <span className="muted">· optional</span>
              </label>
              <input value={description} onChange={(e) => setDescription(e.target.value)} maxLength={350} />
            </div>
          )}

          <div className={`cr-preview ${infoComplete ? 'ready' : ''}`}>
            <span className="cr-preview-ico" aria-hidden>
              {localOnly ? <Icon name="laptop" size={14} /> : visibility === 'private' ? <Icon name="lock" size={14} /> : <Icon name="globe" size={14} />}
            </span>
            <span className="grow ellipsis">
              <strong>{localOnly ? name || 'name' : `${owner || 'owner'}/${name || 'name'}`}</strong>
              <span className="mono small muted"> → {localPath || 'folder'}</span>
            </span>
            <span className={`cr-preview-dot ${infoComplete ? 'ok' : ''}`} />
          </div>
          {addingAccount && <AddAccountDialog onClose={() => setAddingAccount(false)} onAdded={(a) => (setAccountId(a.id), setLocalOnly(false))} />}
        </div>
      </Modal>
    );
  }

  // ------------------------------------------------------------------ workflow
  const s = state!;
  const awaitingAuth = s.phase === 'awaiting-auth';
  const done = s.phase === 'done';
  const failed = s.phase === 'failed';
  const cancelled = s.phase === 'cancelled';
  const publishFailed = s.steps.some((x) => x.id === 'publish' && x.status === 'failed');

  return (
    <Modal
      title="Create repository"
      size="md"
      onClose={done || cancelled ? (done ? finish : onClose) : cancelWorkflow}
      busy={busy || settling || s.phase === 'running'}
      working={`Creating ${s.summary.name}`}
      footer={
        <>
          {s.githubUrl && (
            <button className="btn ghost" onClick={() => call('shell:openExternal', { url: s.githubUrl! }).catch(() => undefined)}>
              Open on GitHub
            </button>
          )}
          <span className="spacer" />
          {done && (
            <button className="btn primary" onClick={finish}>
              Open repository
            </button>
          )}
          {cancelled && (
            <button className="btn" onClick={onClose}>
              Close
            </button>
          )}
          {failed && (
            <>
              <button className="btn cancel" onClick={cancelWorkflow} disabled={busy}>
                Cancel
              </button>
              {s.fixes.map((f) => (
                <button key={f.id} className="btn" onClick={() => wf(() => call('create:fix', { workflowId: s.workflowId, fixId: f.id }))} disabled={busy}>
                  {f.label}
                </button>
              ))}
              <button className="btn primary" onClick={() => wf(() => call('create:retry', { workflowId: s.workflowId }))} disabled={busy}>
                {s.incomplete && !publishFailed ? 'Retry local setup' : 'Retry'}
              </button>
            </>
          )}
          {awaitingAuth && (
            <>
              <button className="btn cancel" onClick={cancelWorkflow} disabled={busy}>
                Cancel
              </button>
              <Button variant="main" busy={busy} onClick={authenticate} disabled={!credential}>
                Authenticate
              </Button>
            </>
          )}
        </>
      }
    >
      <div className="repo-modal">
      {error && <ErrorPanel error={error} />}
      <div className="clone-run-head">
        <span className={`clone-run-dot ${s.phase}`} />
        <strong className="ellipsis">{s.summary.localOnly ? s.summary.name : `${s.summary.owner}/${s.summary.name}`}</strong>
        <span className="mono small muted ellipsis grow" title={s.summary.localPath}>
          → {s.summary.localPath}
        </span>
      </div>

      {awaitingAuth && account && (
        <div className="card">
          <h3><Icon name="lock" size={14} /> Sign in as {account.login}</h3>
          <AccountCredentialFields key={credKey} account={account} encryptionAvailable={!!accounts?.encryptionAvailable} purpose="create this repository" onChange={onCred} />
        </div>
      )}

      {s.incomplete && (
        <Notice tone={cancelled ? 'info' : 'warn'}>
          {s.incomplete}
        </Notice>
      )}
      {done && (
        <Notice tone="ok">
          <strong>Created.</strong> {s.summary.localOnly && 'Make the first commit in Changes.'}
        </Notice>
      )}
      <WorkflowSteps steps={s.steps} onReviewAuth={awaitingAuth ? () => setCredKey((k) => k + 1) : undefined} />
      </div>
    </Modal>
  );
}
