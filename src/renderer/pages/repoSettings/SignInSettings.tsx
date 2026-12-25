import { useState } from 'react';
import { SignInAs, signInReady, type SignInDraft } from '../../components/SignInAs';
import { call } from '../../services/api';
import { useApp } from '../../state/AppState';
import { Button } from '../../components/ui/Button';

/** Security & Access → "Sign in as". Once saved, no action asks how to sign in. */
export function SignInSettings() {
  const { activeRepo, bump, toast, showError } = useApp();
  const repo = activeRepo!;
  const saved = repo.settings.signIn;
  const savedSsh = repo.settings.sshKeyPath ? repo.settings.sshKeyPath.split(/[\/]/).pop()! : null;
  const [draft, setDraft] = useState<SignInDraft>(saved ?? { commit: 'account', others: 'account' });
  const [busy, setBusy] = useState(false);
  const dirty = !saved || saved.commit !== draft.commit || saved.others !== draft.others || (saved.appKeyPath ?? '') !== (draft.appKeyPath ?? '') || (saved.appId ?? '') !== (draft.appId ?? '') || !!draft.sshPub;
  // The App ID is verified again whenever the App or its key changes; an unchanged saved App needs no new check.
  const sameApp = draft.others === 'app' && saved?.others === 'app' && saved.appKeyPath === draft.appKeyPath && saved.appId === draft.appId;
  const ready = signInReady(draft, !!savedSsh) || sameApp;

  const save = async () => {
    setBusy(true);
    try {
      if (draft.others === 'ssh' && draft.sshPub) await call('ssh:useForRepo', { repoId: repo.id, pubPath: draft.sshPub });
      await call('repo:updateSettings', { repoId: repo.id, settings: { signIn: { commit: draft.commit, others: draft.others, appKeyPath: draft.others === 'app' ? draft.appKeyPath : undefined, appId: draft.others === 'app' ? draft.appId : undefined } } });
      setDraft((d) => ({ ...d, sshPub: undefined }));
      toast('Sign-in saved · no more asking');
      bump();
    } catch (err) {
      showError(err);
    } finally {
      setBusy(false);
    }
  };
  const clear = async () => {
    try {
      await call('repo:updateSettings', { repoId: repo.id, settings: { signIn: null } });
      toast('Sign-in cleared · actions ask again');
      bump();
    } catch (err) {
      showError(err);
    }
  };

  return (
    <div className="sis">
      <header className="access-head">
        <h3>Sign in as</h3>
        <span className="grow" />
        {saved && (
          <button className="btn ghost sm" onClick={() => void clear()} title="Ask how to sign in again">
            Clear
          </button>
        )}
        <Button variant="main" busy={busy} disabled={!dirty || !ready} onClick={() => void save()}>
          {saved ? 'Save' : 'Set'}
        </Button>
      </header>
      <SignInAs value={draft} onChange={setDraft} account={repo.account?.login ?? null} coords={repo.github} savedSshName={savedSsh} />
    </div>
  );
}
