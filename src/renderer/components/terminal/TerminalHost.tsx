import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import '@xterm/xterm/css/xterm.css';
import { useApp } from '../../state/AppState';
import {
  answerConfirm,
  attachView,
  clearError,
  closeAll,
  closePane,
  closeTabKey,
  focusPane,
  loadShells,
  repoTerms,
  selectTab,
  setMode,
  showTerminalFor,
  minimizeTerminal,
  splitTab,
  useTerminals,
  type TermTab,
} from '../../services/terminals';
import { Button } from '../ui/Button';
import { ConfirmDialog } from '../ui/ConfirmDialog';
import { Icon } from '../ui/Icon';
import { Menu, MenuItem } from '../ui/Menu';
import { Modal } from '../ui/Modal';
import { Notice } from '../ui/Notice';
import { useTopLayer } from '../ui/useTopLayer';
import { shellIcon } from './shellIcon';
import { ShellMenu } from './ShellMenu';

const shortPath = (p: string) => p.replace(/^[A-Za-z]:\\Users\\[^\\]+|^\/(Users|home)\/[^/]+/, '~').replace(/\\/g, '/');

const Ico = ({ d, size = 14 }: { d: string; size?: number }) => (
  <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    <path d={d} />
  </svg>
);
const I = {
  plus: 'M12 5v14M5 12h14',
  split: 'M4 5h16v14H4zM12 5v14',
  expand: 'M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7',
  dock: 'M4 5h16v14H4zM4 14h16',
  close: 'M6 6l12 12M18 6L6 18',
  minimize: 'M5 18h14',
};

function Pane({ id, focused, onFocus, closable }: { id: string; focused: boolean; onFocus: () => void; closable: boolean }) {
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => (host.current ? attachView(id, host.current) : undefined), [id]);
  return (
    <div className={`term-pane${focused ? ' focused' : ''}`} onMouseDown={onFocus}>
      <div ref={host} className="term-pane-body" />
      {closable && (
        <button className="term-pane-x" title="Close pane" onClick={() => closePane(id)}>
          <Ico d={I.close} size={12} />
        </button>
      )}
    </div>
  );
}

/** With more terminals than this, the tabs become one dropdown. */
const MAX_TABS = 3;

const label = (t: TermTab) => (t.n === 1 ? t.name : `${t.name} · ${t.n}`);
const TabIcon = ({ shell, running }: { shell: string; running: boolean }) => (
  <span className={`term-tab-ic${running ? ' run' : ''}`}>
    <Icon name={shellIcon(shell)} />
  </span>
);

/** The current terminal's name; its menu lists them all, to switch to one or close it. */
function TabPicker({ repoId, tabs, current }: { repoId: string; tabs: TermTab[]; current: TermTab }) {
  const s = useTerminals();
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);
  useTopLayer(open, () => setOpen(false), [box, button]);
  const running = (t: TermTab) => t.panes.some((p) => s.busy[p]);
  return (
    <>
      <button ref={button} className="term-tab term-pick on" title={`${tabs.length} terminals`} aria-label={`Terminal: ${label(current)}`} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
        <TabIcon shell={current.name} running={running(current)} />
        <span className="term-tab-name">{label(current)}</span>
        {current.panes.length > 1 && <span className="term-tab-n">{current.panes.length}</span>}
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
          <path d="M2.5 3.8 5 6.3l2.5-2.5" />
        </svg>
      </button>
      {open && (
        <Menu ref={box} from={button} align="left" label="Terminals">
          {tabs.map((t) => (
            <MenuItem
              key={t.key}
              icon={<TabIcon shell={t.name} running={running(t)} />}
              hint={t.panes.length > 1 ? t.panes.length : undefined}
              checked={t === current}
              onClick={() => {
                setOpen(false);
                selectTab(repoId, t.key);
              }}
              onRemove={() => {
                // It asks first while a command runs, and that question takes the menu's place.
                if (running(t)) setOpen(false);
                closeTabKey(repoId, t.key);
              }}
              removeLabel={`Close ${label(t)}`}
            >
              {label(t)}
            </MenuItem>
          ))}
        </Menu>
      )}
    </>
  );
}

function Panel({ repoId, name, path, mode, box }: { repoId: string; name: string; path: string; mode: 'modal' | 'dock'; box?: React.RefObject<HTMLDivElement | null> }) {
  const s = useTerminals();
  const r = repoTerms(s, repoId);
  const tab = r.tabs.find((t) => t.key === r.active) ?? null;
  const plus = useRef<HTMLButtonElement>(null);
  const [picking, setPicking] = useState(false);
  const tabs = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Nothing is returned: scrollIntoView gives back a promise, which React would call as the clean-up.
    void tabs.current?.querySelector('.on')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [r.active]);
  return (
    <div ref={box} className={`term-panel ${mode}`} {...(mode === 'modal' && { role: 'dialog', 'aria-modal': true, 'aria-label': `Terminal · ${name}`, tabIndex: -1 })}>
      <div className="term-bar">
        {tab && r.tabs.length > MAX_TABS ? (
          <TabPicker repoId={repoId} tabs={r.tabs} current={tab} />
        ) : (
          <div className="term-tabs" ref={tabs}>
            {r.tabs.map((t) => (
              <div key={t.key} className={`term-tab${t.key === r.active ? ' on' : ''}`} onClick={() => selectTab(repoId, t.key)} onAuxClick={(e) => e.button === 1 && closeTabKey(repoId, t.key)}>
                <TabIcon shell={t.name} running={t.panes.some((p) => s.busy[p])} />
                <span className="term-tab-name">{label(t)}</span>
                {t.panes.length > 1 && <span className="term-tab-n">{t.panes.length}</span>}
                <button
                  className="term-tab-x"
                  title="Close terminal" aria-label="Close terminal"
                  onClick={(e) => {
                    e.stopPropagation();
                    closeTabKey(repoId, t.key);
                  }}
                >
                  <Ico d={I.close} size={11} />
                </button>
              </div>
            ))}
          </div>
        )}
        <button ref={plus} className="term-btn" title="New terminal" aria-haspopup="menu" aria-expanded={picking} onClick={() => (picking ? setPicking(false) : void loadShells().then(setPicking))}>
          <Ico d={I.plus} />
        </button>
        {picking && <ShellMenu repoId={repoId} from={plus} align="left" onClose={() => setPicking(false)} />}
        <span className="term-cwd" title={path}>
          {shortPath(path)}
        </span>
        <button className="term-btn" title="Split" onClick={() => void splitTab(repoId)} disabled={!tab || tab.panes.length >= 4}>
          <Ico d={I.split} />
        </button>
        {mode === 'dock' ? (
          <button className="term-btn" title="Expand" onClick={() => setMode('modal')}>
            <Ico d={I.expand} />
          </button>
        ) : (
          <button className="term-btn" title="Minimize to panel" onClick={() => setMode('dock')}>
            <Ico d={I.dock} />
          </button>
        )}
        <button className="term-btn" title="Minimize" onClick={() => minimizeTerminal()}>
          <Ico d={I.minimize} />
        </button>
        <button className="term-btn" title="Close all terminals" onClick={() => closeAll(repoId)}>
          <Ico d={I.close} />
        </button>
      </div>
      <div className="term-body">
        {r.tabs.map((t) => (
          <div key={t.key} className="term-split" style={{ display: t.key === r.active ? 'flex' : 'none' }}>
            {t.panes.map((p) => (
              <Pane key={p} id={p} focused={t.panes.length > 1 && t.focus === p} closable={t.panes.length > 1} onFocus={() => focusPane(repoId, t.key, p)} />
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}

/** Integrated terminal: a large pop-up, or docked above the footer; one set of shells per repository. */
export function TerminalHost() {
  const { view, activeRepo } = useApp();
  const s = useTerminals();
  const [height, setHeight] = useState(260);
  const repo = view === 'repo' ? activeRepo : null;
  // Switching repository shows that repository's own terminal state (closed unless it was opened there).
  const activeId = activeRepo?.id ?? null;
  useEffect(() => showTerminalFor(activeId), [activeId]);

  const box = useRef<HTMLDivElement>(null);
  useTopLayer(!!repo && s.mode === 'modal', () => setMode('dock'), box, { modal: true });

  const drag = (e: React.MouseEvent) => {
    const y0 = e.clientY;
    const h0 = height;
    const move = (ev: MouseEvent) => setHeight(Math.max(120, Math.min(window.innerHeight - 200, h0 + y0 - ev.clientY)));
    const up = () => {
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', up);
    };
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', up);
  };

  const overlays = (
    <>
      {s.confirm && (
        <ConfirmDialog title={s.confirm.title} impact={s.confirm.text} danger confirmLabel={s.confirm.label} onConfirm={() => answerConfirm(true)} onCancel={() => answerConfirm(false)} />
      )}
      {s.error && (
        <Modal title="Terminal" size="sm" alert onClose={clearError} footer={<Button onClick={clearError}>Close</Button>}>
          <Notice tone="danger">{s.error}</Notice>
        </Modal>
      )}
    </>
  );

  if (!repo || s.mode === 'closed') return overlays;
  if (s.mode === 'modal')
    return (
      <>
        {createPortal(
          <div className="modal-backdrop">
            <Panel repoId={repo.id} name={repo.name} path={repo.path} mode="modal" box={box} />
          </div>,
          document.body,
        )}
        {overlays}
      </>
    );
  return (
    <>
      <div className="term-dock" style={{ height }}>
        <div className="term-grip" onMouseDown={drag} />
        <Panel repoId={repo.id} name={repo.name} path={repo.path} mode="dock" />
      </div>
      {overlays}
    </>
  );
}
