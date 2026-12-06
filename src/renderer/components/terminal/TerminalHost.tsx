import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import '@xterm/xterm/css/xterm.css';
import { useApp } from '../../state/AppState';
import {
  answerConfirm,
  attachView,
  clearError,
  closePane,
  closeTabKey,
  focusPane,
  newTab,
  repoTerms,
  selectTab,
  setMode,
  showTerminalFor,
  minimizeTerminal,
  splitTab,
  useTerminals,
  type TermTab,
} from '../../services/terminals';

const shortPath = (p: string) => p.replace(/^[A-Za-z]:\\Users\\[^\\]+|^\/(Users|home)\/[^/]+/, '~').replace(/\\/g, '/');

const Ico = ({ d, size = 14 }: { d: string; size?: number }) => (
  <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    <path d={d} />
  </svg>
);
export const TERM_ICON = 'M4 5h16a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1zM7 10l3 2-3 2M12 15h5';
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

function Panel({ repoId, name, path, mode }: { repoId: string; name: string; path: string; mode: 'modal' | 'dock' }) {
  const s = useTerminals();
  const r = repoTerms(s, repoId);
  const tab = r.tabs.find((t) => t.key === r.active) ?? null;
  const label = (t: TermTab) => (t.n === 1 ? name : `${name} · ${t.n}`);
  return (
    <div className={`term-panel ${mode}`}>
      <div className="term-bar">
        <div className="term-tabs">
          {r.tabs.map((t) => (
            <div key={t.key} className={`term-tab${t.key === r.active ? ' on' : ''}`} onClick={() => selectTab(repoId, t.key)} onAuxClick={(e) => e.button === 1 && closeTabKey(repoId, t.key)}>
              <span className={`term-tab-ic${t.panes.some((p) => s.busy[p]) ? ' run' : ''}`}>
                <Ico d={TERM_ICON} size={13} />
              </span>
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
          <button className="term-btn" title="New terminal" onClick={() => void newTab(repoId)}>
            <Ico d={I.plus} />
          </button>
        </div>
        <span className="term-cwd" title={path}>
          {shortPath(path)}
        </span>
        <button className="term-btn" title="Split" onClick={() => void splitTab(repoId)} disabled={!!tab && tab.panes.length >= 4}>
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
        <button className="term-btn" title="Hide" onClick={() => setMode('closed')}>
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
        {!r.tabs.length && (
          <button className="term-empty" onClick={() => void newTab(repoId)}>
            <Ico d={I.plus} /> New terminal
          </button>
        )}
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

  useEffect(() => {
    if (s.mode !== 'modal') return;
    const on = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !s.confirm && !document.querySelector('.modal-backdrop')) setMode('dock');
    };
    window.addEventListener('keydown', on);
    return () => window.removeEventListener('keydown', on);
  }, [s.mode, s.confirm]);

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
      {s.confirm &&
        createPortal(
          <div className="term-confirm-back" onMouseDown={() => answerConfirm(false)}>
            <div className="term-confirm" onMouseDown={(e) => e.stopPropagation()}>
              <p>{s.confirm.text}</p>
              <div className="term-confirm-row">
                <button className="btn sm" onClick={() => answerConfirm(false)}>
                  Cancel
                </button>
                <button className="btn sm danger" autoFocus onClick={() => answerConfirm(true)}>
                  Close
                </button>
              </div>
            </div>
          </div>,
          document.body,
        )}
      {s.error &&
        createPortal(
          <div className="term-confirm-back" onMouseDown={clearError}>
            <div className="term-confirm" onMouseDown={(e) => e.stopPropagation()}>
              <p>{s.error}</p>
              <div className="term-confirm-row">
                <button className="btn sm" autoFocus onClick={clearError}>
                  OK
                </button>
              </div>
            </div>
          </div>,
          document.body,
        )}
    </>
  );

  if (!repo || s.mode === 'closed') return overlays;
  if (s.mode === 'modal')
    return (
      <>
        {createPortal(
          <div className="term-modal-back" onMouseDown={(e) => e.target === e.currentTarget && setMode('dock')}>
            <Panel repoId={repo.id} name={repo.name} path={repo.path} mode="modal" />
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
