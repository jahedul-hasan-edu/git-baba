import { useCallback, useEffect, useState } from 'react';
import type { SignInConfig, SshLocalKey } from '../../shared/types';
import { call } from '../services/api';
import { AppKeyFiles } from './AppKeyFiles';
import { Select } from './Select';
import { SshKeysModal } from './SshKeysModal';

type Others = SignInConfig['others'];
const OTHERS: [Others, string, string][] = [
  ['account', '👤', 'Account'],
  ['ssh', '🔑', 'SSH'],
  ['app', '🤖', 'GitHub App'],
];

export interface SignInDraft extends SignInConfig {
  /** SSH: the chosen key's .pub path in ~/.ssh (saved with ssh:useForRepo). */
  sshPub?: string;
}

/**
 * "Sign in as": Commit (Account / GPG) and Others (Account / SSH / GitHub App: push, pull, fetch, publish,
 * merge, delete, deploy…). The SSH key or App key is picked right under it.
 */
export function SignInAs({ value, onChange, account, appLinked, onLinkApp, savedSshName }: {
  value: SignInDraft;
  onChange: (v: SignInDraft) => void;
  account?: string | null;
  /** A GitHub App is linked to the repository (settings) — or will be, from the key (create). */
  appLinked?: boolean;
  onLinkApp?: () => void;
  /** File name of the key already remembered for the repository. */
  savedSshName?: string | null;
}) {
  const [keys, setKeys] = useState<SshLocalKey[] | null>(null);
  const [sshSetup, setSshSetup] = useState(false);
  const loadKeys = useCallback(() => void call('ssh:listKeys').then((r) => setKeys(r.keys.filter((k) => k.match))).catch(() => setKeys([])), []);
  useEffect(() => {
    if (value.others === 'ssh' && keys === null) loadKeys();
  }, [value.others, keys, loadKeys]);
  useEffect(() => {
    // Preselect the first key when none is chosen (and none is remembered yet).
    if (value.others === 'ssh' && !value.sshPub && !savedSshName && keys?.length) onChange({ ...value, sshPub: keys[0].pubPath });
  }, [value, keys, savedSshName, onChange]);

  const row = (label: string, ico: string, opts: [string, string, string, string?][], cur: string, pick: (v: string) => void) => (
    <div className="am-row">
      <span className="am-ico">{ico}</span>
      <span className="am-label">{label}</span>
      <div className="am-opts" role="radiogroup" aria-label={label}>
        {opts.map(([v, i, l, off]) => (
          <button key={v} type="button" role="radio" aria-checked={cur === v} className={`am-opt ${cur === v ? 'on' : ''}`} disabled={!!off} title={off ?? (v === 'account' && account ? `As ${account}` : undefined)} onClick={() => cur !== v && pick(v)}>
            <span>{i}</span> {l}
          </button>
        ))}
      </div>
    </div>
  );

  return (
    <div className="sia-as">
      <div className="am">
        {row('Commit', '✎', [['account', '👤', 'Account'], ['gpg', '🔏', 'GPG', 'Coming soon']], value.commit, (v) => onChange({ ...value, commit: v as SignInConfig['commit'] }))}
        {row('Others', '⇅', OTHERS.map(([v, i, l]) => [v, i, l]), value.others, (v) => onChange({ ...value, others: v as Others }))}
      </div>
      {value.others === 'ssh' && (
        <div className="cr-auth-pick">
          <span className="cr-auth-k">🔑 SSH key</span>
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
          <button type="button" className="btn ghost small" onClick={() => setSshSetup(true)}>
            {keys?.length ? 'Manage' : 'Set up SSH'}
          </button>
        </div>
      )}
      {value.others === 'app' && (
        <>
          {appLinked === false && onLinkApp && (
            <div className="cr-auth-pick">
              <span className="cr-auth-k">🤖 App</span>
              <span className="muted small grow">Not linked</span>
              <button type="button" className="btn ghost small" onClick={onLinkApp}>
                Link App
              </button>
            </div>
          )}
          <div className="cr-auth-pick top">
            <span className="cr-auth-k">🤖 App key</span>
            <AppKeyFiles value={value.appKeyPath ?? null} onPick={(f) => onChange({ ...value, appKeyPath: f.path })} />
          </div>
        </>
      )}
      {sshSetup && <SshKeysModal onClose={() => (setSshSetup(false), loadKeys())} />}
    </div>
  );
}

/** Ready to save: the chosen method has what it needs. */
export const signInReady = (v: SignInDraft, savedSsh = false) => (v.others === 'ssh' ? !!v.sshPub || savedSsh : v.others === 'app' ? !!v.appKeyPath : true);
