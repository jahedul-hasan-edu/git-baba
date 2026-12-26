import { useState } from 'react';
import { SignInAs, signInReady, type SignInDraft } from '../../components/SignInAs';
import { call } from '../../services/api';
import { useApp } from '../../state/AppState';
import { Badge } from '../../components/ui/Badge';
import { Button } from '../../components/ui/Button';

/** Security & Access → "Sign in as". Once saved, no action asks how to sign in. */
export function SignInSettings() {
  const { activeRepo, bump, toast, showError } = useApp();
  const repo = activeRepo!;
  const saved = repo.settings.signIn;
  const savedSsh = repo.settings.sshKeyPath ? repo.settings.sshKeyPath.split(/[\\/]/).pop()! : null;
  // Until something is changed here, it shows what is saved (which may still be set by itself).
  const [edited, setDraft] = useState<SignInDraft | null>(null);
  const draft: SignInDraft = edited ?? saved ?? { commit: 'account', others: 'account' };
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
      setDraft({ ...draft, sshPub: undefined });
      toast('Sign-in saved · no more asking');
      bump();
    } catch (err) {
      showError(err);
    } finally {
      setBusy(false);
    }
  };
  const automatic = async () => {
    try {
      await call('repo:updateSettings', { repoId: repo.id, settings: { signIn: null } });
      setDraft(null);
      toast('Sign-in is automatic again');
      bump();
    } catch (err) {
      showError(err);
    }
  };

  return (
    <div className="sis">
      <header className="access-head">
        <h3>Sign in as</h3>
        {saved?.auto && <Badge title="An SSH key that works for this repository, or your account">Auto</Badge>}
        <span className="grow" />
        {saved && !saved.auto && (
          <button className="btn ghost sm" onClick={() => void automatic()} title="Let Git Baba choose: a working SSH key, or your account">
            Automatic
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
