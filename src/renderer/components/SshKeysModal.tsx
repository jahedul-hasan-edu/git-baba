import { useCallback, useEffect, useMemo, useState } from 'react';
import type { SshKeyType, SshLocalKey, SshTestResult } from '../../shared/types';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';
import { Modal } from './Modal';
import { maskPublicKey } from './SshKeyFields';
import { SecureActionDialog } from './github/SecureActionDialog';
import { keyBody, keyFileNameProblem, passphraseStrength, shortFingerprint, suggestKeyFileName, takenKeyNames } from '../pages/account/settings/keyNames';

const nameOf = (k: SshLocalKey) => k.pubPath.replace(/^.*[\\/]/, '').replace(/\.pub$/, '');
const typeOf = (k: SshLocalKey) => {
  const t = k.type.replace(/^ssh-/, '').replace(/^ecdsa-sha2-.*/, 'ecdsa');
  return t === 'rsa' && k.publicKey.split(/\s+/)[1]?.length > 600 ? 'rsa 4096' : t;
};

function KeyGlyph({ size = 15 }: { size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <circle cx="7.5" cy="15.5" r="3.5" />
      <path d="m10 13 9-9M16 7l2.5 2.5M14 9l2 2" />
    </svg>
  );
}
function Lock({ open }: { open: boolean }) {
  return (
    <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <rect x="5" y="11" width="14" height="10" rx="2" />
      <path d={open ? 'M8 11V7a4 4 0 0 1 7.5-2' : 'M8 11V7a4 4 0 0 1 8 0v4'} />
    </svg>
  );
}
function Eye() {
  return (
    <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12Z" />
      <circle cx="12" cy="12" r="3" />
    </svg>
  );
}

/** "3 days ago" for a date. */
function ago(iso: string): string {
  const d = Math.floor((Date.now() - new Date(iso).getTime()) / 86400000);
  if (d < 1) return 'today';
  if (d === 1) return 'yesterday';
  if (d < 30) return `${d} days ago`;
  if (d < 365) return `${Math.floor(d / 30)} month${d < 60 ? '' : 's'} ago`;
  return `${Math.floor(d / 365)} year${d < 730 ? '' : 's'} ago`;
}

/** SSH keys on this computer: see each key (passphrase, on GitHub or not), copy / test / add it, or make a new one. */
export function SshKeysModal({ onClose }: { onClose: () => void }) {
  const { toast, activeAccount } = useApp();
  const [keys, setKeys] = useState<SshLocalKey[] | null>(null);
  const [dir, setDir] = useState('~/.ssh');
  const [onGitHub, setOnGitHub] = useState<Set<string> | null>(null);
  const [sel, setSel] = useState<string | 'new'>('new');
  const [error, setError] = useState<string | null>(null);
  const [upload, setUpload] = useState<SshLocalKey | null>(null);
  const [test, setTest] = useState<SshTestResult | 'busy' | null>(null);
  /** Passphrase for testing a protected key: asked for before the test, and again when the test says it is needed or wrong. */
  const [testPass, setTestPass] = useState('');
  const [askPass, setAskPass] = useState(false);

  // New key form
  const [name, setName] = useState('');
  const [type, setType] = useState<SshKeyType>('ed25519');
  const [usePass, setUsePass] = useState(true);
  const [pass, setPass] = useState('');
  const [pass2, setPass2] = useState('');
  const [show, setShow] = useState(false);
  const [addAfter, setAddAfter] = useState(true);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const l = await call('ssh:listKeys');
      // Newest first; keys without a known date go last.
      const sorted = [...l.keys].sort((x, y) => (y.createdAt ? Date.parse(y.createdAt) : 0) - (x.createdAt ? Date.parse(x.createdAt) : 0));
      setKeys(sorted);
      setDir(l.directory);
      return sorted;
    } catch (err) {
      setError(toFriendly(err).message);
      setKeys([]);
      return [];
    }
  }, []);
  const loadRemote = useCallback(() => {
    if (!activeAccount) return setOnGitHub(new Set());
    void call('gh:acctSshKeys')
      .then((r) => setOnGitHub(new Set(r.authentication.map((k) => keyBody(k.key)))))
      .catch(() => setOnGitHub(new Set()));
  }, [activeAccount]);
  useEffect(() => {
    void load().then((l) => l.length && setSel(l[0].pubPath));
    loadRemote();
  }, [load, loadRemote]);

  const taken = useMemo(() => takenKeyNames((keys ?? []).map((k) => k.pubPath)), [keys]);
  useEffect(() => {
    if (!name && keys) setName(suggestKeyFileName(type, activeAccount?.login, taken));
  }, [keys, name, type, taken, activeAccount?.login]);

  const key = sel === 'new' ? null : (keys ?? []).find((k) => k.pubPath === sel) ?? null;
  const nameProblem = keyFileNameProblem(name, taken);
  const strength = passphraseStrength(pass);
  const passOk = !usePass || (pass.length > 0 && pass === pass2);
  const canGenerate = !nameProblem && passOk && !busy;
  const shortDir = dir.replace(/^.*[\\/](\.ssh)$/, '~/$1');

  const generate = async () => {
    setBusy(true);
    setError(null);
    try {
      const k = await call('ssh:generateKey', { type, fileName: name.trim(), comment: activeAccount?.login ?? '', passphrase: usePass ? pass : '' });
      toast(`New ${type} key created: ${nameOf(k)}`);
      await load();
      setSel(k.pubPath);
      setName('');
      setPass('');
      setPass2('');
      if (addAfter && activeAccount) setUpload(k);
    } catch (err) {
      setError(toFriendly(err).message);
    } finally {
      setBusy(false);
    }
  };

  const copy = async (k: SshLocalKey) => {
    try {
      await call('app:copyText', { text: k.publicKey });
      toast('Public key copied');
    } catch (err) {
      setError(toFriendly(err).message);
    }
  };
  const runTest = async (k: SshLocalKey) => {
    // A protected key needs its passphrase first.
    if (k.match?.encrypted && !testPass) {
      setAskPass(true);
      setTest(null);
      return;
    }
    setTest('busy');
    try {
      const r = await call('ssh:testConnection', { pubPath: k.pubPath, passphrase: testPass || undefined });
      if (r.reason === 'passphrase-needed' || r.reason === 'passphrase-wrong') setAskPass(true);
      else if (r.ok) setAskPass(false);
      setTest(r);
    } catch (err) {
      setTest(null);
      setError(toFriendly(err).message);
    }
  };

  const isOn = (k: SshLocalKey) => !!onGitHub?.has(keyBody(k.publicKey));

  const footer =
    sel === 'new' ? (
      <>
        <button className="btn" onClick={onClose}>
          Cancel
        </button>
        <button className="btn primary" disabled={!canGenerate} onClick={() => void generate()} title={nameProblem ?? (!passOk ? 'The passphrases do not match' : '')}>
          {busy ? 'Generating…' : 'Generate key'}
        </button>
      </>
    ) : (
      <button className="btn" onClick={onClose}>
        Close
      </button>
    );

  return (
    <Modal
      title={
        <span className="skm-title">
          SSH keys <span className="skm-dir mono">{shortDir} on this computer</span>
        </span>
      }
      icon={
        <span className="tk-head-ico">
          <KeyGlyph size={16} />
        </span>
      }
      size="wide"
      onClose={onClose}
      footer={footer}
    >
      <div className="skm">
        <div className="skm-list">
          {keys === null && <div className="small muted skm-pad">Reading ~/.ssh…</div>}
          {keys?.map((k) => (
            <button key={k.pubPath} className={`skm-item ${sel === k.pubPath ? 'on' : ''}`} onClick={() => (setSel(k.pubPath), setTest(null), setTestPass(''), setAskPass(false))} title={k.pubPath}>
              <span className="skm-item-text">
                <strong className="mono ellipsis">{nameOf(k)}</strong>
                <span className="small muted">{typeOf(k)}</span>
              </span>
              <span className={`skm-lock ${k.match?.encrypted ? 'on' : 'open'}`} title={k.match ? (k.match.encrypted ? 'Protected by a passphrase' : 'No passphrase') : 'Private key not found'}>
                <Lock open={!k.match?.encrypted} />
              </span>
              <span className={`skm-dot ${isOn(k) ? 'on' : ''}`} title={isOn(k) ? 'On GitHub' : 'Not on GitHub'} />
            </button>
          ))}
          <button className={`skm-item skm-new ${sel === 'new' ? 'on' : ''}`} onClick={() => setSel('new')}>
            ＋ New key
          </button>
        </div>

        <div className="skm-main">
          {error && <div className="banner danger small">{error}</div>}
          {sel === 'new' ? (
            <>
              <h3 className="skm-h">New SSH key</h3>
              <label className="skm-label">Name</label>
              <div className={`skm-name ${nameProblem && name ? 'bad' : ''}`}>
                <input value={name} onChange={(e) => setName(e.target.value)} spellCheck={false} aria-label="Key file name" />
                <span className="mono small muted">{shortDir}/{name.trim() || '…'}</span>
              </div>
              {nameProblem && name && <div className="small skm-err">{nameProblem}</div>}
              <div className="skm-types">
                {(
                  [
                    ['ed25519', 'Ed25519', 'Recommended'],
                    ['rsa', 'RSA 4096', 'Older servers'],
                  ] as const
                ).map(([v, t, s]) => (
                  <button key={v} type="button" className={`skm-type ${type === v ? 'on' : ''}`} onClick={() => setType(v)}>
                    <strong>{t}</strong>
                    <span className="small muted">{s}</span>
                  </button>
                ))}
              </div>
              <label className="skm-switch">
                <input type="checkbox" checked={usePass} onChange={(e) => setUsePass(e.target.checked)} />
                <span className="skm-track" aria-hidden>
                  <i />
                </span>
                <span>
                  <strong>Passphrase</strong>
                  <span className="small muted">Asked once per session</span>
                </span>
              </label>
              {usePass && (
                <>
                  <div className="skm-pass">
                    <div className="skm-in">
                      <input type={show ? 'text' : 'password'} value={pass} onChange={(e) => setPass(e.target.value)} placeholder="Passphrase" autoComplete="new-password" aria-label="Passphrase" />
                      <button type="button" className="skm-eye" onClick={() => setShow((s) => !s)} title={show ? 'Hide' : 'Show'}>
                        <Eye />
                      </button>
                    </div>
                    <div className="skm-in">
                      <input type={show ? 'text' : 'password'} value={pass2} onChange={(e) => setPass2(e.target.value)} placeholder="Repeat" autoComplete="new-password" aria-label="Repeat passphrase" />
                      {pass2 && <span className={`skm-match ${pass === pass2 ? 'ok' : 'bad'}`}>{pass === pass2 ? '✓' : '✕'}</span>}
                    </div>
                  </div>
                  {pass && (
                    <div className={`skm-strength s${strength.score}`}>
                      {[1, 2, 3, 4].map((i) => (
                        <i key={i} className={i <= strength.score + (strength.score === 3 ? 0 : 0) ? 'on' : ''} />
                      ))}
                      <span>{strength.label}</span>
                    </div>
                  )}
                </>
              )}
              <label className="check skm-check" title={activeAccount ? '' : 'Sign in to a GitHub account first'}>
                <input type="checkbox" checked={addAfter && !!activeAccount} disabled={!activeAccount} onChange={(e) => setAddAfter(e.target.checked)} />
                <span>Add to GitHub after creating</span>
              </label>
            </>
          ) : key ? (
            <>
              <h3 className="skm-h mono">{nameOf(key)}</h3>
              <div className="skm-chips">
                <span className="skm-chip">{typeOf(key)}</span>
                <span className={`skm-chip ${key.match?.encrypted ? 'violet' : 'warn'}`}>{key.match ? (key.match.encrypted ? 'Passphrase' : 'No passphrase') : 'Private key missing'}</span>
                <span className={`skm-chip ${isOn(key) ? 'ok' : ''}`}>{onGitHub === null ? 'Checking GitHub…' : isOn(key) ? 'On GitHub' : 'Not on GitHub'}</span>
              </div>
              <dl className="skm-kv">
                <dt>Created</dt>
                <dd title={key.createdAt ? new Date(key.createdAt).toLocaleString() : undefined}>{key.createdAt ? `${new Date(key.createdAt).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' })} · ${ago(key.createdAt)}` : 'Unknown'}</dd>
                <dt>Fingerprint</dt>
                <dd className="mono">{shortFingerprint(key.fingerprint)}</dd>
                <dt>File</dt>
                <dd className="mono ellipsis" title={key.pubPath}>
                  {key.pubPath}
                </dd>
                <dt>Public key</dt>
                <dd className="mono ellipsis">{maskPublicKey(key.publicKey)}</dd>
              </dl>
              <div className="skm-acts">
                <button className="btn sm" onClick={() => void copy(key)}>
                  Copy public key
                </button>
                {!isOn(key) && activeAccount && (
                  <button className="btn sm primary" onClick={() => setUpload(key)}>
                    Add to GitHub
                  </button>
                )}
                {key.match && (
                  <button className="btn sm" onClick={() => void runTest(key)} disabled={test === 'busy'}>
                    {test === 'busy' ? 'Testing…' : 'Test connection'}
                  </button>
                )}
              </div>
              {askPass && key.match && (
                <form
                  className="skm-pass"
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (testPass) void runTest(key);
                  }}
                >
                  <input
                    type="password"
                    autoFocus
                    value={testPass}
                    onChange={(e) => setTestPass(e.target.value)}
                    placeholder="Key passphrase"
                    autoComplete="off"
                    spellCheck={false}
                    aria-label="Key passphrase"
                  />
                  <button className="btn sm primary" type="submit" disabled={!testPass || test === 'busy'}>
                    {test === 'busy' ? 'Testing…' : 'Test'}
                  </button>
                </form>
              )}
              {test && test !== 'busy' && <div className={`small skm-test ${test.ok ? 'ok' : 'bad'}`}>{test.ok ? `✓ Works — GitHub knows this key as ${test.login ?? 'you'}` : test.message}</div>}
            </>
          ) : null}
        </div>
      </div>

      {upload && (
        <SecureActionDialog
          title="Add SSH key to GitHub"
          icon="⬆"
          confirmLabel="Add to GitHub"
          repoId=""
          methods={['session', 'pat']}
          needs="the “Git SSH keys” account permission (fine-grained) or the admin:public_key scope (classic)"
          onClose={() => setUpload(null)}
          onConfirm={async (auth) => {
            await call('gh:acctAddSshKey', { kind: 'authentication', title: `${nameOf(upload)} (Git Baba)`, key: upload.publicKey, auth, confirmed: true });
            toast('Key added to GitHub');
            setUpload(null);
            loadRemote();
          }}
        >
          <div className="card">
            <dl className="kv">
              <dt>Title</dt>
              <dd>{nameOf(upload)} (Git Baba)</dd>
              <dt>Key</dt>
              <dd className="mono small">{maskPublicKey(upload.publicKey)}</dd>
            </dl>
          </div>
        </SecureActionDialog>
      )}
    </Modal>
  );
}
