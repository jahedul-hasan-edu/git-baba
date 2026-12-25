import { setSettingsSection } from '../services/settingsNav';
import { useApp } from '../state/AppState';
import { Icon } from './ui/Icon';

/**
 * Sign-in is managed per repository in Security & access ("Sign in as"); no action offers a choice.
 * Shown where an action needs it and it is not set yet: one link to that page.
 */
export function SignInRequired({ onOpen }: { onOpen?: () => void }) {
  const { setView, setRepoTab } = useApp();
  const open = () => {
    onOpen?.();
    setView('repo');
    setSettingsSection('access');
    setRepoTab('settings');
  };
  return (
    <div className="sir">
      <span className="small muted"><Icon name="lock" size={14} /> Sign-in not set</span>
      <button type="button" className="btn sm" onClick={open}>
        Set up in Security &amp; access
      </button>
    </div>
  );
}
