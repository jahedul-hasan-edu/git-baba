import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import type { ChangeKind, FileDiff } from '../../../shared/types';
import { fitMenu } from '../../components/menuFit';
import { call } from '../../services/api';
import { buildDraft, type DraftFile } from '../../services/commitDraft';
import { useApp } from '../../state/AppState';
import { Busy, Button, IconButton } from '../../components/ui/Button';
import { useTopLayer } from '../../components/ui/useTopLayer';
import { Menu, MenuItem, MenuSep } from '../../components/ui/Menu';
import { Icon } from '../../components/ui/Icon';

const TYPES: [string, ReactNode, string][] = [
  ['feat', <Icon name="sparkle" />, 'A new feature'],
  ['fix', <Icon name="bug" />, 'A bug fix'],
  ['docs', <Icon name="file-text" />, 'Documentation only'],
  ['style', <Icon name="palette" />, 'Formatting, no code change'],
  ['refactor', <Icon name="refresh" />, 'Code change that neither fixes a bug nor adds a feature'],
  ['perf', <Icon name="bolt" />, 'Performance improvement'],
  ['test', <Icon name="flask" />, 'Adding or fixing tests'],
  ['chore', <Icon name="wrench" />, 'Build, tooling, dependencies'],
];
const PREFIX = /^(\w+)(\(([^)]*)\))?(!)?:\s?/;

export type CommitAction = 'commit' | 'commit-push' | 'amend' | 'review';

export interface StagedFile {
  path: string;
  kind: ChangeKind;
  add: number;
  del: number;
  /** Where the diff is read from: staged files by default; unstaged / untracked when nothing is staged yet. */
  area?: 'staged' | 'unstaged' | 'untracked';
}

interface Props {
  repoId: string;
  message: string;
  setMessage: (m: string) => void;
  staged: StagedFile[];
  canCommit: boolean;
  /** Label of the main button, e.g. "Commit staged (3)". */
  primaryLabel: string;
  blockedReason: string | null;
  /** Amend is offered only while the last commit exists locally only. */
  amendAllowed: boolean;
  amendHint: string;
  busy: boolean;
  /** The checked-out branch: its name hints at the commit type and may carry an issue reference. */
  branch: string | null;
  onCommit: (action: CommitAction) => void;
}

/** Reads each file's diff (staged, or the working changes when nothing is staged yet) (the biggest first, a handful at a time) so the draft can say what actually changed. */
async function readStagedDiffs(repoId: string, staged: StagedFile[]): Promise<DraftFile[]> {
  const MAX_READ = 60;
  const queue = [...staged].sort((x, y) => y.add + y.del - (x.add + x.del)).slice(0, MAX_READ);
  const diffs = new Map<string, FileDiff | null>();
  const worker = async () => {
    for (let f = queue.shift(); f !== undefined; f = queue.shift()) diffs.set(f.path, await call('git:diffFile', { repoId, path: f.path, area: f.area ?? 'staged' }).catch(() => null));
  };
  await Promise.all(Array.from({ length: 6 }, worker));
  return staged.map((f) => ({ ...f, diff: diffs.get(f.path) ?? null }));
}

/** Commit composer: type chip, summary with a 72-character counter, optional description, Generate, and the commit split button. */
export function CommitComposer({ repoId, message, setMessage, staged, canCommit, primaryLabel, blockedReason, amendAllowed, amendHint, busy, branch, onCommit }: Props) {
  const [subject, ...rest] = message.split('\n');
  const body = rest.join('\n').replace(/^\n/, '');
  const [showBody, setShowBody] = useState(!!body);
  const [drafted, setDrafted] = useState<number | null>(null);
  const [typeMenu, setTypeMenu] = useState(false);
  const [moreMenu, setMoreMenu] = useState(false);
  const draftKey = `gb.draft.${repoId}`;
  const m = PREFIX.exec(subject);
  const type = m?.[1] ?? null;
  const scope = m?.[3] ?? '';
  const text = m ? subject.slice(m[0].length) : subject;

  // Restore / keep the draft for this repository.
  useEffect(() => {
    try {
      const d = localStorage.getItem(draftKey);
      if (d && !message) setMessage(d);
    } catch {
      /* drafts are a convenience */
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [draftKey]);
  // A commit undone from the Push window puts its message back here.
  useEffect(() => {
    const on = (e: Event) => {
      const d = (e as CustomEvent<{ repoId: string; message: string }>).detail;
      if (d?.repoId === repoId && !message.trim()) setMessage(d.message);
    };
    window.addEventListener('gb:draft-restored', on);
    return () => window.removeEventListener('gb:draft-restored', on);
  }, [repoId, message, setMessage]);
  useEffect(() => {
    try {
      if (message) localStorage.setItem(draftKey, message);
      else localStorage.removeItem(draftKey);
    } catch {
      /* ignore */
    }
  }, [draftKey, message]);
  // A cleared message (after a commit) drops the "drafted" note.
  useEffect(() => {
    if (!message) setDrafted(null);
    if (body) setShowBody(true);
  }, [message, body]);

  const compose = (t: string | null, sc: string, tx: string, b: string) => {
    const head = t ? `${t}${sc ? `(${sc})` : ''}: ${tx}` : tx;
    const msg = b.trim() ? `${head}\n\n${b}` : head;
    setMessage(msg);
    return msg;
  };
  const { toast } = useApp();
  const [reading, setReading] = useState(false);
  const lastDraft = useRef('');
  /**
   * Reads the changes (staged, or all working changes when nothing is staged) and drafts the type, summary and description (rules, not AI — nothing leaves the
   * computer). Text you wrote yourself is never overwritten: only what is still empty, or an untouched draft, is filled.
   */
  const generate = async () => {
    if (!staged.length || reading) return;
    setReading(true);
    try {
      const files = await readStagedDiffs(repoId, staged);
      const d = buildDraft(files, { branch });
      const mine = message.trim() !== '' && message !== lastDraft.current;
      const keepText = mine && text.trim() !== '';
      const keepBody = mine && body.trim() !== '';
      const keepType = mine && !!type;
      if (keepText && keepBody && keepType) {
        toast('Your summary and description are kept — clear one of them to draft it again', 'info');
        return;
      }
      const msg = compose(keepType ? type : d.type, keepType ? scope : d.scope, keepText ? text : d.subject, keepBody ? body : d.body);
      lastDraft.current = mine ? '' : msg;
      setShowBody(true);
      setDrafted(files.length);
    } finally {
      setReading(false);
    }
  };
  const len = subject.length;

  // Menus: the type list under its chip, the commit options above the button.
  const typeBtn = useRef<HTMLButtonElement>(null);
  const typeRef = useRef<HTMLDivElement>(null);
  const moreBtn = useRef<HTMLButtonElement>(null);
  const moreRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (typeMenu && typeRef.current && typeBtn.current) {
      const b = typeBtn.current.getBoundingClientRect();
      fitMenu(typeRef.current, b.left, b.top - typeRef.current.offsetHeight - 6);
    }
  }, [typeMenu]);
  useLayoutEffect(() => {
    if (moreMenu && moreRef.current && moreBtn.current) {
      const b = moreBtn.current.getBoundingClientRect();
      fitMenu(moreRef.current, b.right - moreRef.current.offsetWidth, b.top - moreRef.current.offsetHeight - 6);
    }
  }, [moreMenu]);
  useTopLayer(typeMenu, () => setTypeMenu(false), [typeRef, typeBtn]);
  useTopLayer(moreMenu, () => setMoreMenu(false), [moreRef, moreBtn]);

  const run = (a: CommitAction) => {
    setMoreMenu(false);
    onCommit(a);
  };

  return (
    <div
      className="cc2"
      onKeyDown={(e) => {
        if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && canCommit && !busy) {
          e.preventDefault();
          onCommit(e.shiftKey ? 'commit-push' : 'commit');
        }
      }}
    >
      <div className={`cc2-box ${showBody ? 'open' : ''}`}>
        <div className="cc2-line">
          <button ref={typeBtn} className={`cc2-type ${type ? 'set' : ''}`} onClick={() => setTypeMenu((o) => !o)} title="Commit type (conventional commits)" aria-haspopup="menu" aria-expanded={typeMenu}>
            {type ? `${type}${scope ? `(${scope})` : ''}` : 'type'}
            <svg width="9" height="9" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
              <path d="M2.5 3.8 5 6.3l2.5-2.5" />
            </svg>
          </button>
          <input
            className="cc2-subject"
            value={text}
            onChange={(e) => compose(type, scope, e.target.value, body)}
            placeholder="Summary (required)"
            spellCheck
            aria-label="Commit summary"
          />
          <span className={`cc2-count ${len > 72 ? 'long' : len > 50 ? 'ok' : ''}`} title="Keep the summary under 50 characters (72 at most)">
            {len}/72
          </span>
        </div>
        {showBody && (
          <textarea className="cc2-body" rows={4} value={body} onChange={(e) => compose(type, scope, text, e.target.value)} placeholder="Description — why this change, anything reviewers should know…" aria-label="Commit description" />
        )}
        <div className="cc2-tools">
          <button className={`cc2-icon ${showBody ? 'on' : ''}`} onClick={() => setShowBody((s) => !s)} title={showBody ? 'Hide description' : 'Add description'} aria-label={showBody ? 'Hide description' : 'Add description'} aria-pressed={showBody}>
            <svg width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden>
              <path d="M2.5 4h11M2.5 7.5h11M2.5 11h5.5" />
              {showBody ? <path d="M10.5 12.5h3.5" /> : <path d="M10.5 12.5h3.5M12.25 10.75v3.5" />}
            </svg>
          </button>
          <span className="grow" />
          {drafted !== null && (
            <span className="cc2-drafted" title={`Drafted from ${drafted} ${staged.every((f) => (f.area ?? 'staged') === 'staged') ? 'staged' : 'changed'} file${drafted === 1 ? '' : 's'} — edit it freely`} aria-label="Drafted from the changes">
              <Icon name="sparkle" size={14} />
            </span>
          )}
          {drafted !== null ? (
            <button className="cc2-icon" onClick={() => void generate()} disabled={!staged.length || reading} aria-busy={reading || undefined} title="Draft again (your own edits are kept)">
              <Busy on={reading}><Icon name="refresh" size={14} /></Busy>
            </button>
          ) : (
            <button
              className="cc2-gen"
              onClick={() => void generate()}
              disabled={!staged.length || reading}
              aria-busy={reading || undefined}
              title={staged.length ? 'Read the changes and draft a type, summary and description — no AI, nothing leaves your computer' : 'No changes to describe'}
            >
              <Busy on={reading}><Icon name="sparkle" size={14} /></Busy> Generate
            </button>
          )}
        </div>
      </div>

      <div className="cc2-go ui-split">
        <Button variant="main" busy={busy} disabled={!canCommit} onClick={() => onCommit('commit')} title={blockedReason ?? 'Commit (Ctrl+Enter)'}>
          {primaryLabel}
        </Button>
        <IconButton ref={moreBtn} variant="main" size="md" className="ui-split-caret" label="More commit options" disabled={busy} onClick={() => setMoreMenu((o) => !o)} aria-haspopup="menu" aria-expanded={moreMenu}>
          <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <path d="M2.5 3.8 5 6.3l2.5-2.5" />
          </svg>
        </IconButton>
      </div>
      {blockedReason && blockedReason !== 'Write a summary to commit.' && <div className="cc2-foot">{blockedReason}</div>}

      {typeMenu && (
        <Menu ref={typeRef} className="ui-menu-at" label="Kind of change" onClick={() => setTypeMenu(false)}>
          {TYPES.map(([t, ico, desc]) => (
            <MenuItem key={t} icon={ico} hint={desc} checked={type === t} onClick={() => compose(t, scope, text, body)}>
              {t}
            </MenuItem>
          ))}
          {type && (
            <>
              <MenuSep />
              <MenuItem icon={<Icon name="close" />} onClick={() => compose(null, '', text, body)}>
                No type
              </MenuItem>
            </>
          )}
        </Menu>
      )}

      {moreMenu && (
        <Menu ref={moreRef} className="ui-menu-at" label="More commit options">
          <MenuItem note="Save staged changes locally" hint={<kbd>Ctrl ↵</kbd>} disabled={!canCommit} onClick={() => run('commit')}>
            Commit
          </MenuItem>
          <MenuItem note="Commit, then push to the remote" hint={<kbd>Ctrl ⇧ ↵</kbd>} disabled={!canCommit} onClick={() => run('commit-push')}>
            Commit &amp; push
          </MenuItem>
          <MenuItem note={amendHint} disabled={!amendAllowed || !canCommit} onClick={() => run('amend')}>
            Amend last commit
          </MenuItem>
          <MenuItem note="Check files, author and signing first" disabled={!canCommit} onClick={() => run('review')}>
            Commit with review
          </MenuItem>
        </Menu>
      )}
    </div>
  );
}
