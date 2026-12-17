import { useEffect, useRef, useState, type MouseEvent } from 'react';
import type { AppMenuId } from '../../shared/api';
import logoUrl from '../assets/logo.png';
import { call } from '../services/api';
import { getTheme } from '../services/theme';
import { useApp } from '../state/AppState';

const LABEL: Record<AppMenuId, string> = { file: 'File', view: 'View', help: 'Help' };

/** The CSS colour value as #rrggbb, or null when it is not a plain hex colour. */
function hexVar(name: string): string | null {
  const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  if (/^#[0-9a-f]{6}$/i.test(v)) return v;
  if (/^#[0-9a-f]{3}$/i.test(v)) return `#${[...v.slice(1)].map((c) => c + c).join('')}`;
  // Any other CSS colour (color-mix, rgb…): let a 1px canvas turn it into pixels.
  try {
    const ctx = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
    if (!ctx || !v) return null;
    ctx.clearRect(0, 0, 1, 1);
    ctx.fillStyle = '#000';
    ctx.fillStyle = v;
    ctx.fillRect(0, 0, 1, 1);
    const [r, g, bl] = ctx.getImageData(0, 0, 1, 1).data;
    return `#${[r, g, bl].map((n) => n.toString(16).padStart(2, '0')).join('')}`;
  } catch {
    return null;
  }
}

/**
 * The window's title bar, VS Code style: app icon, name and the File / Help menus on the left, the system's
 * own minimise / maximise / close buttons on the right. The bar can be dragged to move the window, and
 * double-clicked to maximise. Menus open as native pop-ups under their titles.
 */
export function TitleBar() {
  const { info } = useApp();
  const [menus, setMenus] = useState<AppMenuId[]>(['file', 'help']);
  const [open, setOpen] = useState<AppMenuId | null>(null);
  const refs = useRef<Partial<Record<AppMenuId, HTMLButtonElement | null>>>({});
  const mac = info?.platform === 'darwin';
  const native = '__TAURI_INTERNALS__' in window;

  useEffect(() => {
    void call('app:menus').then(setMenus).catch(() => undefined);
  }, []);

  // Keep the window-button area in the theme's colours.
  useEffect(() => {
    const paint = () => {
      const color = hexVar('--bg-0');
      const symbolColor = hexVar('--text-2');
      if (color && symbolColor) void call('app:titleBar', { color, symbolColor, theme: getTheme() }).catch(() => undefined);
    };
    paint();
    const obs = new MutationObserver(() => window.setTimeout(paint, 0));
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'class'] });
    return () => obs.disconnect();
  }, []);

  const show = async (id: AppMenuId) => {
    const el = refs.current[id];
    if (!el) return;
    const r = el.getBoundingClientRect();
    setOpen(id);
    try {
      await call('app:menuPopup', { menu: id, x: r.left, y: r.bottom, theme: getTheme() });
    } finally {
      setOpen((o) => (o === id ? null : o));
    }
  };

  // Alt+F / Alt+H open the menus, like a native menu bar.
  useEffect(() => {
    const on = (e: KeyboardEvent) => {
      if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      const id = menus.find((m) => LABEL[m][0].toLowerCase() === e.key.toLowerCase());
      if (!id) return;
      e.preventDefault();
      void show(id);
    };
    window.addEventListener('keydown', on);
    return () => window.removeEventListener('keydown', on);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [menus]);

  const win = (action: 'minimize' | 'maximize' | 'close' | 'drag') => void call('app:window', { action }).catch(() => undefined);
  // Tauri runs frameless: the bar itself moves the window, and a double-click maximises.
  const onBarDown = (e: MouseEvent) => {
    if (!native || e.button !== 0 || e.target !== e.currentTarget || e.detail > 1) return;
    win('drag');
  };

  return (
    <div className={`titlebar ${mac ? 'mac' : ''} ${native ? 'frameless' : ''}`} onMouseDown={onBarDown} onDoubleClick={(e) => native && e.target === e.currentTarget && win('maximize')}>
      {!mac && <img className="tb-logo" src={logoUrl} alt="" width={16} height={16} draggable={false} />}
      <nav className="tb-menus" role="menubar">
        {menus.map((id) => (
          <button
            key={id}
            ref={(el) => {
              refs.current[id] = el;
            }}
            role="menuitem"
            aria-haspopup="menu"
            aria-expanded={open === id}
            className={`tb-menu ${open === id ? 'on' : ''}`}
            onClick={() => void show(id)}
          >
            <u>{LABEL[id][0]}</u>
            {LABEL[id].slice(1)}
          </button>
        ))}
      </nav>
      {native && (
        <div className="tb-win">
          <button className="tb-wb" onClick={() => win('minimize')} aria-label="Minimize" title="Minimize">
            <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden><path d="M0 5h10" stroke="currentColor" /></svg>
          </button>
          <button className="tb-wb" onClick={() => win('maximize')} aria-label="Maximize" title="Maximize">
            <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden><rect x="0.5" y="0.5" width="9" height="9" fill="none" stroke="currentColor" /></svg>
          </button>
          <button className="tb-wb close" onClick={() => win('close')} aria-label="Close" title="Close">
            <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden><path d="M0 0l10 10M10 0L0 10" stroke="currentColor" /></svg>
          </button>
        </div>
      )}
    </div>
  );
}
