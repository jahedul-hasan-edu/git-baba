import { useCallback, useEffect, useRef, useState } from 'react';
import type { FriendlyError, PushPreview } from '../../shared/types';
import { AuthMethodPicker, type AuthSelection } from '../components/AuthMethodPicker';
import { Modal, Spinner, Working } from '../components/Modal';
import { ResultCard, type ResultAction } from '../components/ResultCard';
import { call, toFriendly } from '../services/api';
import { ownerRepoFromUrl } from '../services/format';
import { useApp } from '../state/AppState';
import { logError } from '../services/errorLog';
import { Snack } from '../components/Snack';

/** A one-line, human reason for the snackbar; the full story goes to Logs. */
function pushProblem(e: FriendlyError): string {
  const v = e.pushRules?.violations[0];
  if (v) return `GitHub didn't accept the push: ${v.title.replace(/\.$/, '').toLowerCase()}. See Logs for details.`;
  return `Push didn't go through — ${e.title.replace(/\.$/, '')}. See Logs for details.`;
}

interface Props {
  repoId: string;
  onClose: () => void;
  onDone: () => void;
  onRequestPull?: () => void;
}

/** Where it goes (from → to, how many commits and files) and who pushes it. A fresh authentication is required every time. */
export function PushDialog({ repoId, onClose, onDone }: Props) {
  const { repos, info, setPrDraft, setRepoTab, toast } = useApp();
  const repo = repos.find((r) => r.id === repoId);
  const [preview, setPreview] = useState<PushPreview | null>(null);
  const [auth, setAuth] = useState<AuthSelection>({ input: null, summary: '' });
  const [authKey] = useState(0);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ summary: string; authDescription: string; tokenRevoked: boolean | null } | null>(null);
  // "Sign in as" saved: push without showing anything. The dialog only appears as the fallback, to choose another way.
  const configured = !!repo?.settings.signIn;
  const [fallback, setFallback] = useState<string | null>(null);
  const silent = configured && fallback === null;
  const started = useRef(false);
  useEffect(() => {
    if (!silent || !preview || started.current) return;
    started.current = true;
    if (!preview.commits.length && !preview.isNewRemoteBranch) {
      toast('Nothing to push', 'info');
      return onClose();
    }
    void (async () => {
      toast(`Pushing ${preview.branch}…`, 'info');
      try {
        const r = await call('push:execute', { repoId, confirmationId: preview.confirmationId, auth: { method: 'configured' } });
        const n = preview.commits.length;
        toast(preview.isNewRemoteBranch ? `Published ${preview.branch}` : `Pushed ${n} commit${n === 1 ? '' : 's'} · ${r.authDescription}`, 'success');
        onDone();
      } catch (err) {
        const friendly = toFriendly(err);
        logError('Push', friendly);
        // A confirmation is single use: read the push again, then ask how to sign in.
        setFallback(friendly.message);
        setPreview(null);
        void load();
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [silent, preview]);

  const load = useCallback(async () => {
    try {
      setPreview(await call('push:prepare', { repoId }));
    } catch (err) {
      const friendly = toFriendly(err);
      logError('Push', friendly);
      toast(`Can't push right now — ${friendly.title.replace(/\.$/, '')}. See Logs for details.`, 'warning');
      onClose();
    }
  }, [repoId, toast, onClose]);

  useEffect(() => {
    void load();
  }, [load]);

  const push = async () => {
    if (!preview || !auth.input) return;
    setBusy(true);
    try {
      setResult(await call('push:execute', { repoId, confirmationId: preview.confirmationId, auth: auth.input }));
    } catch (err) {
      const friendly = toFriendly(err);
      logError('Push', friendly);
      toast(pushProblem(friendly), 'warning');
      onClose();
    } finally {
      setBusy(false);
    }
  };

  if (silent && !result) return null;

  if (result) {
    const n = preview?.commits.length ?? 0;
    const left = preview?.uncommittedFiles.length ?? 0;
    const gh = repo?.github;
    const branch = preview?.branch ?? '';
    const isNew = !!preview?.isNewRemoteBranch;
    const actions: ResultAction[] = [];
    if (gh && branch) {
      actions.push({
        label: '⇄ Create pull request',
        primary: isNew,
        title: `Open a pull request from ${branch}`,
        run: () => {
          setPrDraft({ base: '', head: preview?.remoteBranch ?? branch });
          setRepoTab('pulls');
          onDone();
        },
      });
      actions.push({ label: 'View on GitHub ↗', run: () => void call('shell:openExternal', { url: `https://github.com/${gh.owner}/${gh.repo}/tree/${encodeURIComponent(preview?.remoteBranch ?? branch)}` }).catch(() => undefined) });
    }
    return (
      <ResultCard
        tone={left || result.tokenRevoked === false ? 'warn' : 'ok'}
        title={isNew ? <>Published {branch}</> : <>Pushed {n} commit{n === 1 ? '' : 's'}</>}
        subtitle={
          n === 0
            ? 'Branch pointer moved — no new commits to upload.'
            : left
              ? `${left} uncommitted file${left === 1 ? '' : 's'} left behind`
              : result.tokenRevoked === false
                ? `${branch} → ${preview?.remote}/${preview?.remoteBranch}. The temporary token was not revoked; it expires within 1 hour`
                : `${branch} → ${preview?.remote}/${preview?.remoteBranch}`
        }
        chips={[
          <>
            ⎇ {branch} → ☁ {preview?.remote}/{preview?.remoteBranch}
          </>,
        ]}
        sha={preview?.headOid}
        actions={actions}
        note={
          <>
            Signed in with {result.authDescription}
            {result.tokenRevoked === true && ' · temporary token revoked ✓'}
            {result.tokenRevoked === false && ' · temporary token not revoked — it expires within 1 hour'}
          </>
        }
        details={result.summary}
        onClose={onDone}
      />
    );
  }

  return (
    <Modal
      title="Push"
      icon="⬆"
      onClose={onClose}
      locked={busy}
      working={busy && preview ? <Working from={`⎇ ${preview.branch}`} to={`☁ ${preview.remote}/${preview.remoteBranch}`} label={preview.isNewRemoteBranch ? 'Publishing' : `Pushing ${preview.commits.length} commit${preview.commits.length === 1 ? '' : 's'}`} /> : null}
      size="normal"
      footer={
        <>
          <span className="grow" />
          <button className="btn cancel" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button className="btn primary" onClick={push} disabled={!preview || !auth.input || busy}>
            {preview?.isNewRemoteBranch
                  ? `⬆ Publish ${preview.branch}`
                  : `⬆ Push ${preview?.commits.length ?? 0} commit${preview?.commits.length === 1 ? '' : 's'}`}
          </button>
        </>
      }
    >
      {!preview && <Spinner label="Preparing…" />}
      {preview && (
        <div className="pu">
          {/* The route: what goes where, at a glance. */}
          <div className="pu-route">
            <div className="pu-end">
              <span className="pu-k">From</span>
              <span className="pu-branch">⎇ {preview.branch}</span>
            </div>
            <div className="pu-wire">
              <span className="pu-wire-label">
                {preview.commits.length} commit{preview.commits.length === 1 ? '' : 's'} · {preview.files.length} file{preview.files.length === 1 ? '' : 's'}
              </span>
            </div>
            <div className="pu-end right">
              <span className="pu-k">To</span>
              <span className="pu-branch remote">
                ☁ {preview.remote}/{preview.remoteBranch}
                {preview.isNewRemoteBranch && <span className="pu-new">new</span>}
              </span>
            </div>
          </div>
          {/* Who pushes: the credential used for this push. */}
          <div className="pu-as">
            {fallback && <Snack kind="warn">{fallback}</Snack>}
            <AuthMethodPicker
              key={authKey}
              forceChoose={!!fallback}
              options={preview.authOptions}
              githubApp={preview.githubApp}
              savedSshKey={preview.savedSshKey}
              repoId={repoId}
              purpose="push"
              remoteOwnerRepo={ownerRepoFromUrl(preview.remoteUrl)}
              canSave={!!repo?.settings.allowSavedCredentials && !!info?.encryptionAvailable}
              onChange={setAuth}
            />
          </div>
        </div>
      )}
    </Modal>
  );
}
