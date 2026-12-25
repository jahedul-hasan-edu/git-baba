import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { requestQuickMerge } from '../../services/quickMerge';
import { useTopLayer } from '../../components/ui/useTopLayer';
import { Menu, MenuHead, MenuItem } from '../../components/ui/Menu';
import { Icon } from '../../components/ui/Icon';

export type RefKind = 'local' | 'remote' | 'tag' | 'made-on';

export interface RefActions {
  /** Show only this ref's history. */
  filter: (ref: string) => void;
  /** Switch to (or check out) a branch. */
  switchTo: (name: string, kind: 'local' | 'remote') => void;
  copy: (text: string, what: string) => void;
  current: string | null;
}

export const RefActionsContext = createContext<RefActions | null>(null);

interface Props {
  name: string;
  kind: RefKind;
  color: string;
  /** Checked-out branch. */
  head?: boolean;
  /** Remotes that have a branch of the same name ("origin" → origin/name). */
  remotes?: string[];
  title?: string;
}

const ICON: Record<RefKind, ReactNode> = { local: <Icon name="branch" />, remote: <Icon name="cloud" />, tag: <Icon name="tag" />, 'made-on': <Icon name="branch" /> };
const LABEL: Record<RefKind, string> = { local: 'Local branch', remote: 'Remote branch', tag: 'Tag', 'made-on': 'Made on branch' };

/**
 * A branch / tag chip you can act on (GitLens-style): it lights up on hover, expands to the full name,
 * and a click opens a card with what the ref is and what you can do with it.
 */
export function RefChip({ name, kind, color, head, remotes = [], title }: Props) {
  const actions = useContext(RefActionsContext);
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const btn = useRef<HTMLSpanElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  const short = kind === 'remote' ? name.slice(name.indexOf('/') + 1) : name;

  useLayoutEffect(() => {
    if (!open || !btn.current) return;
    const r = btn.current.getBoundingClientRect();
    setPos({ left: Math.max(8, Math.min(r.left, window.innerWidth - 300)), top: r.bottom + 6 > window.innerHeight - 220 ? r.top - 6 : r.bottom + 6 });
  }, [open]);
  useLayoutEffect(() => {
    // Flip above the chip when there is no room below.
    const el = pop.current;
    if (!el || !pos || !btn.current) return;
    const r = btn.current.getBoundingClientRect();
    if (pos.top < r.top) el.style.top = `${r.top - el.offsetHeight - 6}px`;
  }, [pos]);
  useTopLayer(open, () => setOpen(false), [pop, btn]);
  useEffect(() => {
    if (!open) return;
    const scroll = () => setOpen(false);
    document.addEventListener('scroll', scroll, true);
    return () => document.removeEventListener('scroll', scroll, true);
  }, [open]);

  const run = (fn: () => void) => () => {
    setOpen(false);
    fn();
  };
  const isCurrent = !!actions?.current && (kind === 'local' || kind === 'made-on') && actions.current === name;

  return (
    <>
      <span
        ref={btn}
        className={`rchip ${kind} ${head ? 'head' : ''} ${open ? 'open' : ''}`}
        style={{ ['--lc' as string]: color }}
        title={title ?? `${LABEL[kind]} ${name}${remotes.length ? `\nAlso on ${remotes.map((r) => `${r}/${name}`).join(', ')}` : ''}\nClick for actions · double-click to ${kind === 'tag' ? 'show its history' : 'check out'}`}
        onClick={(e) => {
          e.stopPropagation();
          setOpen((o) => !o);
        }}
        onDoubleClick={(e) => {
          e.stopPropagation();
          setOpen(false);
          // Branches check out on double-click; a tag still narrows the history to it.
          if (kind === 'tag') actions?.filter(name);
          else actions?.switchTo(name, kind === 'remote' ? 'remote' : 'local');
        }}
      >
        <span className="rchip-ico">{head ? <Icon name="ok" size={14} /> : ICON[kind]}</span>
        <span className="rchip-name">{kind === 'remote' ? <><span className="rchip-remote">{name.slice(0, name.indexOf('/') + 1)}</span>{short}</> : name}</span>
        {remotes.length > 0 && <span className="rchip-cloud" title={remotes.map((r) => `${r}/${name}`).join(', ')}><Icon name="cloud" size={14} /></span>}
      </span>
      {open &&
        actions &&
        pos &&
        createPortal(
          <Menu ref={pop} className="ui-menu-at" label={`Actions for ${name}`} style={pos} onClick={(e) => e.stopPropagation()}>
            <MenuHead name={<span className="mono">{name}</span>}>
              {head ? 'Checked out · ' : ''}
              {LABEL[kind]}
              {remotes.length ? ` · on ${remotes.join(', ')}` : kind === 'local' ? ' · not published' : ''}
            </MenuHead>
            <MenuItem icon={<Icon name="target" />} hint={kind === 'tag' ? 'dbl-click' : undefined} onClick={run(() => actions.filter(name))}>
              Show only {kind === 'tag' ? 'history up to this tag' : 'this branch’s history'}
            </MenuItem>
            {(kind === 'local' || kind === 'made-on') && !isCurrent && !name.includes(' ') && (
              <MenuItem icon={<Icon name="swap" />} hint="dbl-click" onClick={run(() => actions.switchTo(name, 'local'))}>
                Switch to this branch…
              </MenuItem>
            )}
            {kind === 'remote' && (
              <MenuItem icon={<Icon name="download" />} hint="dbl-click" onClick={run(() => actions.switchTo(name, 'remote'))}>
                Check out locally…
              </MenuItem>
            )}
            {remotes.length > 0 && (
              <MenuItem icon={<Icon name="cloud" />} onClick={run(() => actions.filter(`${remotes[0]}/${name}`))}>
                Show {remotes[0]}/{name}
              </MenuItem>
            )}
            {kind !== 'tag' && (
              <MenuItem icon={<Icon name="merge" />} onClick={run(() => requestQuickMerge(isCurrent || !actions.current ? { source: name } : { source: name, target: actions.current }))}>
                {isCurrent || !actions.current ? 'Merge this branch…' : `Merge into ${actions.current}…`}
              </MenuItem>
            )}
            <MenuItem icon={<Icon name="copy" />} onClick={run(() => actions.copy(name, kind === 'tag' ? 'Tag' : 'Branch name'))}>
              Copy {kind === 'tag' ? 'tag' : 'name'}
            </MenuItem>
          </Menu>,
          document.body,
        )}
    </>
  );
}
