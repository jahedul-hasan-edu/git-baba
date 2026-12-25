import { useState } from 'react';
import type { RepoSummary } from '../../shared/types';
import { Spinner } from '../components/ui/Modal';
import { call } from '../services/api';
import { useApp } from '../state/AppState';
import { Icon } from '../components/ui/Icon';

/** A repository whose folder was moved or deleted: point it at the new folder, or take it off the list. */
export function MissingRepo({ repo }: { repo: RepoSummary }) {
  const { refreshRepos, toast, bump, showError } = useApp();
  const [busy, setBusy] = useState<'locate' | 'remove' | null>(null);

  const locate = async () => {
    const pick = await call('dialog:pickDirectory', { purpose: 'open' }).catch(() => null);
    if (!pick) return;
    setBusy('locate');
    try {
      await call('repo:relocate', { repoId: repo.id, selectionId: pick.selectionId });
      await refreshRepos();
      bump();
      toast(`${repo.name} now opens from ${pick.path}`, 'success');
    } catch (err) {
      showError(err);
    } finally {
      setBusy(null);
    }
  };

  const remove = async () => {
    setBusy('remove');
    try {
      await call('repo:remove', { repoId: repo.id });
      await refreshRepos();
      toast(`Removed ${repo.name} from Git Baba`, 'success');
    } catch (err) {
      showError(err);
      setBusy(null);
    }
  };

  return (
    <div className="mrp">
      <span className="mrp-ico" aria-hidden><Icon name="warn" size={14} /></span>
      <div className="mrp-text">
        <strong>Folder not found</strong>
        <code title={repo.path}>{repo.path}</code>
      </div>
      <div className="mrp-acts">
        <button className="btn primary sm" onClick={() => void locate()} disabled={!!busy}>
          {busy === 'locate' ? <Spinner /> : <Icon name="folder" size={14} />} Locate folder…
        </button>
        <button className="btn ghost sm" onClick={() => void remove()} disabled={!!busy}>
          {busy === 'remove' ? <Spinner /> : null} Remove
        </button>
      </div>
    </div>
  );
}
