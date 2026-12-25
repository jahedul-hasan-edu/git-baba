import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import type { SignInConfig, SshLocalKey } from '../../shared/types';
import { call, toFriendly } from '../services/api';
import { AppKeyFiles } from './AppKeyFiles';
import { Select } from './Select';
import { SshKeysModal } from './SshKeysModal';
import { Notice } from './ui/Notice';
import { LoadError } from './ui/LoadError';
import { Button } from './ui/Button';
import { Segmented } from './ui/Segmented';
import { Icon } from './ui/Icon';

type Others = SignInConfig['others'];
const OTHERS: [Others, ReactNode, string][] = [
  ['account', <Icon name="user" />, 'Account'],
  ['ssh', <Icon name="key" />, 'SSH'],
  ['app', <Icon name="bot" />, 'GitHub App'],
];

export interface SignInDraft extends SignInConfig {
  /** SSH: the chosen key's .pub path in ~/.ssh (saved with ssh:useForRepo). */
  sshPub?: string;
  /** GitHub App: the typed App ID was checked against the key in this session. */
  appChecked?: boolean;
}

/**
 * "Sign in as": Commit (Account / GPG) and Others (Account / SSH / GitHub App: push, pull, fetch, publish,
 * merge, delete, deploy…). The SSH key or App key is picked right under it.
 */
export function SignInAs({ value, onChange, account, coords, savedSshName }: {
  value: SignInDraft;
  onChange: (v: SignInDraft) => void;
  account?: string | null;
  /** The repository on GitHub (when it exists): the App's installation on it is checked. */
  coords?: { owner: string; repo: string } | null;
  /** File name of the key already remembered for the repository. */
  savedSshName?: string | null;
}) {
  const [keys, setKeys] = useState<SshLocalKey[] | null>(null);
  const [keysError, setKeysError] = useState<unknown>(null);
  const [sshSetup, setSshSetup] = useState(false);
  const loadKeys = useCallback(() => {
    setKeysError(null);
    call('ssh:listKeys').then((r) => setKeys(r.keys.filter((k) => k.match))).catch(setKeysError);
  }, []);
  useEffect(() => {
    if (value.others === 'ssh' && keys === null && !keysError) loadKeys();
  }, [value.others, keys, keysError, loadKeys]);
  useEffect(() => {
    // Preselect the first key when none is chosen (and none is remembered yet).
    if (value.others === 'ssh' && !value.sshPub && !savedSshName && keys?.length) onChange({ ...value, sshPub: keys[0].pubPath });
  }, [value, keys, savedSshName, onChange]);

  // GitHub App: the App ID is always typed and checked against the chosen key (human verification). Nothing is linked or installed.
  const [appState, setAppState] = useState<{ name?: string; installed?: boolean; error?: string; busy?: boolean } | null>(null);
  const cur = useRef({ value, onChange });
  cur.current = { value, onChange };
  const keyPath = value.others === 'app' ? value.appKeyPath : undefined;
  const detect = useCallback(
    async (path: string, appId: string) => {
      setAppState({ busy: true });
      let handle: string | null = null;
      try {
        const k = await call('github:loadKeyPath', { path });
        handle = k.handle;
        const d = await call('github:detectApp', { keyHandle: k.handle, fileName: k.fileName, appId, owner: coords?.owner, repo: coords?.repo });
        setAppState({ name: d.appName, installed: coords ? !!d.installationId : undefined });
        cur.current.onChange({ ...cur.current.value, appId: d.appId, appChecked: true });
      } catch (err) {
        setAppState({ error: toFriendly(err).message });
        cur.current.onChange({ ...cur.current.value, appChecked: false });
      } finally {
        if (handle) void call('github:discardKey', { handle }).catch(() => undefined);
      }
    },
    [coords?.owner, coords?.repo],
  );
  useEffect(() => setAppState(null), [keyPath]);

  const row = (label: string, ico: ReactNode, opts: [string, ReactNode, string, string?][], cur: string, pick: (v: string) => void) => (
    <div className="am-row">
      <span className="am-ico">{ico}</span>
      <span className="am-label">{label}</span>
      <Segmented
        className="am-opts"
        label={label}
        value={cur}
        onChange={(v) => cur !== v && pick(v)}
        options={opts.map(([v, i, l, off]) => ({ value: v, label: <>{i} {l}</>, disabled: !!off, title: off ?? (v === 'account' && account ? `As ${account}` : undefined) }))}
      />
    </div>
  );

  return (
    <div className="sia-as">
      <div className="am">
        {row('Commit', <Icon name="edit" />, [['account', <Icon name="user" />, 'Account'], ['gpg', <Icon name="sign" />, 'GPG', 'Coming soon']], value.commit, (v) => onChange({ ...value, commit: v as SignInConfig['commit'] }))}
        {row('Others', <Icon name="diverged" />, OTHERS.map(([v, i, l]) => [v, i, l]), value.others, (v) => onChange({ ...value, others: v as Others }))}
      </div>
      {value.others === 'ssh' && !!keysError && <LoadError what="your SSH keys" error={keysError} onRetry={loadKeys} />}
      {value.others === 'ssh' && !keysError && (
        <div className="cr-auth-pick">
          <span className="cr-auth-k"><Icon name="key" size={14} /> SSH key</span>
          {keys?.length ? (
            <Select value={value.sshPub ?? ''} onChange={(e) => onChange({ ...value, sshPub: e.target.value })} placeholder={savedSshName ?? 'Choose a key'} aria-label="SSH key">
              {keys.map((k) => (
                <option key={k.pubPath} value={k.pubPath} data-desc={`${k.type}${k.comment ? ` · ${k.comment}` : ''}`}>
                  {k.match!.fileName}
                </option>
              ))}
            </Select>
          ) : (
            <span className="muted small grow">{keys ? 'No SSH key yet' : 'Loading…'}</span>
          )}
          <button type="button" className="btn ghost sm" onClick={() => setSshSetup(true)}>
            {keys?.length ? 'Manage' : 'Set up SSH'}
          </button>
        </div>
      )}
      {value.others === 'app' && (
        <>
          <div className="cr-auth-pick top">
            <span className="cr-auth-k"><Icon name="bot" size={14} /> App key</span>
            <AppKeyFiles value={value.appKeyPath ?? null} onPick={(f) => onChange({ ...value, appKeyPath: f.path, appId: undefined, appChecked: false })} />
          </div>
          {/* Always typed by the person, then checked: the key must belong to this App. */}
          <div className="cr-auth-pick">
            <span className="cr-auth-k">App ID</span>
            <input className="grow" value={value.appId ?? ''} onChange={(e) => (setAppState(null), onChange({ ...value, appId: e.target.value.replace(/\D/g, '') || undefined, appChecked: false }))} placeholder={keyPath ? 'Enter the App ID' : 'Choose a key first'} disabled={!keyPath} inputMode="numeric" aria-label="App ID" />
            <Button variant="quiet" size="sm" busy={appState?.busy} disabled={!keyPath || !value.appId} onClick={() => keyPath && value.appId && void detect(keyPath, value.appId)} title="Check the key belongs to this App">
              {value.appChecked ? <><Icon name="ok" size={14} /> {appState?.name ?? 'Verified'}</> : 'Check'}
            </Button>
          </div>
          {appState?.error && <Notice tone="warn">{appState.error}</Notice>}
          {appState?.installed === false && <Notice tone="warn">{appState.name} is not installed on this repository.</Notice>}
        </>
      )}
      {sshSetup && <SshKeysModal onClose={() => (setSshSetup(false), loadKeys())} />}
    </div>
  );
}

/** Ready to save: the chosen method has what it needs. */
export const signInReady = (v: SignInDraft, savedSsh = false) => (v.others === 'ssh' ? !!v.sshPub || savedSsh : v.others === 'app' ? !!v.appKeyPath && !!v.appId && !!v.appChecked : true);
