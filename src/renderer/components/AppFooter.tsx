import { useEffect, useMemo, useState, type MouseEvent, type ReactNode } from 'react';
import type { UpdateCheck } from '../../shared/api';
import logoUrl from '../assets/logo.png';
import { call } from '../services/api';
import { useApp } from '../state/AppState';
import { Modal } from './ui/Modal';
import { isMac, keyName, REPLACE_KEYS } from '../services/keys';
import { clearLogs, markLogsSeen, useLogs, type LogEntry } from '../services/errorLog';
import { SearchField } from './ui/SearchField';
import { EmptyState } from './ui/EmptyState';
import { Badge } from './ui/Badge';
import { Icon } from './ui/Icon';
import { Button } from './ui/Button';
import { TerminalButton } from './terminal/TerminalButton';
import { UpdateDialog } from './UpdateDialog';

type Dialog = 'shortcuts' | 'about' | 'edition' | 'logs' | 'update' | null;

/**
 * The slim status footer: app version (and a newer one, when there is), Git and secure-storage state, the open repository's
 * terminal, logs, keyboard shortcuts and the edition. Help lives in the header's menu bar (File / Help). Present on every screen.
 */
export function AppFooter() {
  const { info, view, activeRepoId } = useApp();
  const [dialog, setDialog] = useState<Dialog>(null);
  const logs = useLogs();
  const [update, setUpdate] = useState<UpdateCheck | null>(null);

  // Asked once, when the app opens. Without an answer nothing shows: the next start asks again.
  useEffect(() => {
    call('app:checkUpdate').then((r) => r.status === 'available' && setUpdate(r), () => undefined);
  }, []);

  return (
    <footer className="app-footer">
      <button className="ft-item ft-brand" onClick={() => setDialog('about')} title="About Git Baba">
        <img src={logoUrl} alt="" width={14} height={14} draggable={false} />
        Git Baba <span className="ft-ver">v{info?.version ?? '…'}</span>
      </button>
      {update && (
        <button className="ft-item ft-update" onClick={() => setDialog('update')} title="See what is new and get it">
          <Icon name="up" size={14} /> {update.latest} available
        </button>
      )}
      {/* Only problems show here: Git missing, or no OS encryption for remembered tokens (both in About). */}
      {info && !info.gitVersion && (
        <span className="ft-item static ft-warn" title="Git was not found on this computer">
          <span className="ft-led bad" /> git not found
        </span>
      )}
      {info && !info.encryptionAvailable && (
        <span className="ft-item static ft-warn" title="Operating-system encryption is not available; tokens are not remembered">
          <Icon name="unlock" size={14} /> no secure storage
        </span>
      )}
      <span className="spacer" />
      {view === 'repo' && activeRepoId && <TerminalButton repoId={activeRepoId} />}
      <button
        className={`ft-item ft-logs ${logs.unseen ? 'has' : ''}`}
        onClick={() => {
          markLogsSeen();
          setDialog('logs');
        }}
        title={logs.unseen ? `${logs.unseen} new problem${logs.unseen === 1 ? '' : 's'} — open Logs` : 'Recent problems and their reasons'}
      >
        <Icon name="list" size={14} /> Logs
        {logs.unseen > 0 && <span className="ft-logs-n">{logs.unseen}</span>}
      </button>
      <button className="ft-item" onClick={() => setDialog('shortcuts')} title="Keyboard shortcuts (Ctrl+/)">
        <Icon name="keyboard" size={14} /> Shortcuts
      </button>
      {/* Plan indicator at the far right of the status bar, like GitKraken's. */}
      <button className="ft-plan" onClick={() => setDialog('edition')} title="Community edition — free and open source. See editions and license">
        <span className="ft-plan-ico" aria-hidden>
          <svg viewBox="0 0 16 16" width="11" height="11">
            <path d="M8 1.2 14 4.6v6.8L8 14.8 2 11.4V4.6z" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" />
            <path d="M8 5.2 11 7v3.2L8 12 5 10.2V7z" fill="currentColor" />
          </svg>
        </span>
        Community
      </button>

      {dialog === 'update' && update && <UpdateDialog found={update} onClose={() => setDialog(null)} />}
      {dialog === 'logs' && <LogsDialog entries={logs.entries} onClose={() => setDialog(null)} />}
      {dialog === 'shortcuts' && <ShortcutsDialog onClose={() => setDialog(null)} />}
      {dialog === 'about' && <AboutDialog onClose={() => setDialog(null)} onEdition={() => setDialog('edition')} />}
      {dialog === 'edition' && <EditionDialog onClose={() => setDialog(null)} />}
    </footer>
  );
}

const SHORTCUTS: { group: string; icon: ReactNode; keys: [string[], string][] }[] = [
  {
    group: 'Everywhere',
    icon: <Icon name="globe" />,
    keys: [
      [['Ctrl', '1…9'], 'Switch repository tab'],
      [['Ctrl', '/'], 'Show these shortcuts'],
      [['?'], 'Show these shortcuts'],
      [['F1'], 'Git help center'],
      [['Esc'], 'Close a window or menu'],
    ],
  },
  {
    group: 'Changes workspace',
    icon: <Icon name="commit" />,
    keys: [
      [['Ctrl', 'B'], 'Show / hide the repositories sidebar'],
      [['Ctrl', 'Shift', 'B'], 'Show / hide the branches sidebar'],
      [['Ctrl', 'Shift', 'F'], 'Filter branches, stashes and tags'],
      [['Ctrl', 'Shift', 'N'], 'New branch'],
      [['W'], 'Back to your working changes'],
      [['↑', '↓'], 'Previous / next commit (also J / K)'],
      [['C'], 'Copy the commit SHA'],
      [['B'], 'Branch from the commit'],
      [['T'], 'Tag the commit'],
      [['P'], 'Cherry-pick the commit'],
      [['Shift', 'F10'], 'Commit menu'],
    ],
  },
  {
    group: 'Branches sidebar',
    icon: <Icon name="branch" />,
    keys: [
      [['Click'], 'Show the branch or tag in the graph'],
      [['Double-click'], 'Switch to the branch'],
      [['Drag', '→', 'branch'], 'Merge one branch into another'],
      [['Right-click'], 'All branch, stash and tag actions'],
    ],
  },
  {
    group: 'Staging & commit',
    icon: <Icon name="edit" />,
    keys: [
      [['Space'], 'Stage / unstage the file'],
      [['Del'], 'Discard the file’s changes'],
      [['Ctrl', 'Click'], 'Pick several files'],
      [['Shift', 'Click'], 'Pick a range of files'],
      [['Ctrl', 'A'], 'Pick every file'],
      [['Ctrl', 'Enter'], 'Commit'],
      [['Esc'], 'Close the file diff'],
    ],
  },
  {
    group: 'Opened file',
    icon: <Icon name="file-code" />,
    keys: [
      [['Ctrl', 'F'], 'Find'],
      [REPLACE_KEYS, 'Replace'],
      [isMac ? ['Ctrl', 'G'] : ['F3'], 'Next match'],
      [isMac ? ['Shift', 'Ctrl', 'G'] : ['Shift', 'F3'], 'Previous match'],
      [['Ctrl', 'Enter'], 'Replace all'],
      [['Ctrl', 'S'], 'Save'],
    ],
  },
  {
    group: 'Files of a commit',
    icon: <Icon name="file" />,
    keys: [
      [['↑', '↓'], 'Previous / next file (also [ / ])'],
      [['←', '→'], 'Fold / unfold the folder'],
      [['Home', 'End'], 'First / last file'],
      [['PgUp', 'PgDn'], 'Scroll the changes'],
      [['Ctrl', 'F'], 'Search files & changes'],
      [['S'], 'Side by side / unified'],
      [['T'], 'Tree / path'],
      [['F'], 'Show / hide the files'],
      [['O'], 'View the whole file'],
      [['C'], 'Copy the file path'],
      [['Shift', 'F10'], 'File menu'],
    ],
  },
];

export function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  const [q, setQ] = useState('');
  const groups = useMemo(() => {
    const s = q.trim().toLowerCase();
    return SHORTCUTS.map((g) => ({ ...g, keys: g.keys.filter(([k, d]) => !s || d.toLowerCase().includes(s) || k.join(' ').toLowerCase().includes(s) || g.group.toLowerCase().includes(s)) })).filter((g) => g.keys.length);
  }, [q]);
  return (
    <Modal title="Keyboard shortcuts" icon={<Icon name="keyboard" />} size="lg" onClose={onClose}>
      <SearchField className="mb" autoFocus value={q} onChange={setQ} placeholder="Search shortcuts…" />
      <div className="kb-grid">
        {groups.map((g) => (
          <section key={g.group} className="kb-group">
            <h4>
              <span>{g.icon}</span> {g.group}
            </h4>
            {g.keys.map(([keys, desc]) => (
              <div key={desc + keys.join()} className="kb-row">
                <span className="grow">{desc}</span>
                <span className="kb-keys">
                  {/* Between two others it isn't a key: "Drag → branch". */}
                  {keys.map((k, i) => (k === '→' && i < keys.length - 1 ? <span key={i} className="muted">→</span> : <kbd key={i}>{keyName(k)}</kbd>))}
                </span>
              </div>
            ))}
          </section>
        ))}
        {groups.length === 0 && <div className="muted">No shortcut matches “{q}”.</div>}
      </div>
    </Modal>
  );
}

const AUTHOR_URL = 'https://github.com/jahedul-hasan-edu';
const REPO_URL = `${AUTHOR_URL}/git-baba`;

export function AboutDialog({ onClose, onEdition }: { onClose: () => void; onEdition: () => void }) {
  const { info, toast, showError } = useApp();
  const details = `Git Baba ${info?.version ?? ''}\n${info?.gitVersion ?? 'git not found'}\nPlatform: ${info?.platform ?? ''}\nSecure storage: ${info?.encryptionAvailable ? 'yes' : 'no'}`;
  /** In the browser, also with the middle button: the app's own window stays where it is. */
  const web = (url: string, text: string) => {
    const open = (e: MouseEvent) => {
      e.preventDefault();
      if (e.button !== 2) call('shell:openExternal', { url }).catch(showError);
    };
    return (
      <a href={url} title={url} onClick={open} onAuxClick={open}>
        {text} <Icon name="external" size={14} />
      </a>
    );
  };
  return (
    <Modal
      title="About Git Baba"
      icon={<Icon name="info" />}
      size="sm"
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={() => call('app:copyText', { text: details }).then(() => toast('Version details copied'), showError)}>
            <Icon name="copy" size={14} /> Copy details
          </button>
          <span className="spacer" />
          <button className="btn primary" onClick={onClose}>
            Close
          </button>
        </>
      }
    >
      <div className="about-hero">
        <img src={logoUrl} alt="" width={64} height={64} draggable={false} />
        <div>
          <h2 style={{ margin: 0 }}>Git Baba</h2>
          <div className="muted">Review → authenticate → confirm</div>
          <button className="ft-edition about-edition" onClick={onEdition}>
            <span className="ft-edition-dot" /> Community edition · v{info?.version ?? '…'}
          </button>
        </div>
      </div>
      <p className="small">A security-first Git client: every risky step is explained, reviewed and confirmed, with backups before anything is rewritten.</p>
      <dl className="kv">
        <dt>Version</dt>
        <dd className="mono">{info?.version ?? '…'}</dd>
        <dt>Git</dt>
        <dd className="mono">{info?.gitVersion ?? 'not found'}</dd>
        <dt>Platform</dt>
        <dd className="mono">{info?.platform ?? '…'}</dd>
        <dt>Secure storage</dt>
        <dd>{info?.encryptionAvailable ? <><Icon name="ok" size={14} /> available</> : 'not available'}</dd>
        <dt>License</dt>
        <dd>MIT</dd>
        <dt>Author</dt>
        <dd>{web(AUTHOR_URL, 'Jahedul hasan')}</dd>
        <dt>Repository</dt>
        <dd>{web(REPO_URL, 'jahedul-hasan-edu/git-baba')}</dd>
      </dl>
    </Modal>
  );
}

export function EditionDialog({ onClose }: { onClose: () => void }) {
  const rows: [string, boolean, boolean][] = [
    ['Changes workspace, graph, staging by line', true, true],
    ['Transplant, cherry-pick, rebase, reset with undo', true, true],
    ['GitHub pull requests, Actions, security', true, true],
    ['Multiple accounts, PAT / GitHub App / gh CLI sign-in', true, true],
    ['Use at work and in commercial projects', true, true],
    ['Priority support & onboarding for teams', false, true],
    ['Custom builds and deployment help', false, true],
  ];
  return (
    <Modal title="Edition & license" icon={<Icon name="scale" />} onClose={onClose}>
      <div className="ed-grid">
        <div className="ed-card on">
          <Badge tone="ok">Your edition</Badge>
          <h3>Community</h3>
          <div className="small muted">Free · open source · MIT license</div>
        </div>
        <div className="ed-card">
          <Badge>On request</Badge>
          <h3>Commercial support</h3>
          <div className="small muted">For teams that want help and guarantees</div>
        </div>
      </div>
      <table className="ed-table">
        <tbody>
          {rows.map(([label, c, p]) => (
            <tr key={label}>
              <td>{label}</td>
              <td className={c ? 'text-ok' : 'muted'}>{c ? <Icon name="ok" size={14} /> : '—'}</td>
              <td className={p ? 'text-ok' : 'muted'}>{p ? <Icon name="ok" size={14} /> : '—'}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="small muted">Every feature is in the Community edition. The MIT license allows personal and commercial use; commercial support is an optional service, not a different app.</p>
    </Modal>
  );
}

/** Recent problems, newest first: what happened, why, and what would make it work. Cleared on request (and on restart). */
function LogsDialog({ entries, onClose }: { entries: LogEntry[]; onClose: () => void }) {
  const { toast } = useApp();
  const [open, setOpen] = useState<number | null>(entries[0]?.id ?? null);
  const copy = (e: LogEntry) => {
    const text = [`[${new Date(e.at).toLocaleString()}] ${e.source}: ${e.title}`, e.message, ...e.reasons.map((r) => `- ${r}`), ...e.fixes.map((x) => `Fix: ${x}`), e.technical ? `\n${e.technical}` : ''].filter(Boolean).join('\n');
    void call('app:copyText', { text }).then(() => toast('Copied'));
  };
  return (
    <Modal
      title="Logs"
      icon={<Icon name="list" />}
      onClose={onClose}
      footer={
        <>
          <span className="grow small muted">{entries.length ? `${entries.length} recent problem${entries.length === 1 ? '' : 's'}` : ''}</span>
          <Button onClick={clearLogs} disabled={!entries.length}>
            Clear
          </Button>
          <Button variant="main" onClick={onClose}>
            Close
          </Button>
        </>
      }
    >
      {entries.length === 0 ? (
        <EmptyState icon={<Icon name="ok" />}>No problems recorded</EmptyState>
      ) : (
        <div className="lg-list">
          {entries.map((e) => {
            const isOpen = open === e.id;
            return (
              <div key={e.id} className={`lg-item ${isOpen ? 'open' : ''}`}>
                <button className="lg-head" onClick={() => setOpen(isOpen ? null : e.id)} aria-expanded={isOpen}>
                  <span className="lg-dot" aria-hidden />
                  <span className="lg-src">{e.source}</span>
                  <span className="lg-title">{e.title}</span>
                  <span className="lg-time">{new Date(e.at).toLocaleTimeString()}</span>
                </button>
                {isOpen && (
                  <div className="lg-body">
                    <p>{e.message}</p>
                    {e.reasons.length > 0 && (
                      <>
                        <div className="lg-k">Why</div>
                        <ul>{e.reasons.map((r, i) => <li key={i}>{r}</li>)}</ul>
                      </>
                    )}
                    {e.fixes.length > 0 && (
                      <>
                        <div className="lg-k">What would make it work</div>
                        <ul>{e.fixes.map((r, i) => <li key={i}>{r}</li>)}</ul>
                      </>
                    )}
                    {e.technical && (
                      <details className="lg-tech">
                        <summary>Technical details</summary>
                        <pre>{e.technical}</pre>
                      </details>
                    )}
                    <button className="btn sm" onClick={() => copy(e)}>
                      <Icon name="copy" size={14} /> Copy
                    </button>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </Modal>
  );
}
