import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { readClipboard, writeClipboard } from '../../services/clipboard';
import { useApp } from '../../state/AppState';
import { EditMenu } from './EditMenu';
import { formatBytes, indentUnit } from './FileView';
import { langFor, tokenize } from './syntax';
import { TextHistory, type Snapshot } from './textHistory';
import { offsetOf, press, type EditStart } from './textSpots';

const ROW_H = 20;

/**
 * Editor that looks exactly like the read-only viewer: the same panel, tab, line numbers, colours and status bar.
 * The coloured code is drawn underneath; a transparent textarea with the same font and metrics sits on top, so
 * typing, selection and the caret behave natively. Tab indents with the file's own unit; Ctrl+S saves.
 */
export function CodeEditor({ path, value, onChange, onSave, dirty = false, actions, start }: { path: string; value: string; onChange: (v: string) => void; onSave: () => void; dirty?: boolean; actions?: ReactNode; /** Goes on where the viewer was: same place, with the keys that started the editing. */ start?: EditStart }) {
  const { showError } = useApp();
  const area = useRef<HTMLTextAreaElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const lines = useMemo(() => value.replace(/\r\n/g, '\n').split('\n'), [value]);
  const lang = useMemo(() => langFor(path), [path]);
  const toks = useMemo(() => tokenize(lines, lang.key), [lines, lang.key]);
  const unit = useMemo(() => indentUnit(lines), [lines]);
  const tabs = useMemo(() => lines.some((x) => x.startsWith('\t')), [lines]);
  const crlf = value.includes('\r\n');
  const [caret, setCaret] = useState(1);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const name = path.split('/').pop() || path;

  const [history, setHistory] = useState(() => new TextHistory(value));
  /** The selection before the next change. */
  const before = useRef<[number, number]>([0, 0]);
  /** The selection to set once the changed text is drawn. */
  const next = useRef<[number, number] | null>(null);
  /** A character is being composed (accents, Asian input): it counts once it is finished. */
  const composing = useRef(false);

  const track = (el: HTMLTextAreaElement) => setCaret(el.value.slice(0, el.selectionStart).split('\n').length);
  const select = (from: number, to: number) => {
    const el = area.current!;
    el.setSelectionRange(from, to);
    track(el);
    const box = scroller.current!;
    const y = (el.value.slice(0, to).split('\n').length - 1) * ROW_H;
    if (y < box.scrollTop || y > box.scrollTop + box.clientHeight - 2 * ROW_H) box.scrollTop = Math.max(0, y - box.clientHeight / 2);
  };
  const show = ({ text, start: from, end: to }: Snapshot) => {
    if (text === area.current!.value) return select(from, to);
    next.current = [from, to];
    onChange(text);
  };

  useLayoutEffect(() => {
    if (composing.current) return;
    // Another text from outside, such as the file read again: what was typed before does not fit it.
    if (history.text !== value) setHistory(new TextHistory(value));
    if (next.current) select(...next.current);
    next.current = null;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value]);

  /** Puts `text` in place of the selection, as one step. */
  const insert = (text: string) => {
    const el = area.current!;
    const from = el.selectionStart;
    const to = el.selectionEnd;
    const at = from + text.length;
    const whole = el.value.slice(0, from) + text + el.value.slice(to);
    history.record(whole, [from, to], [at, at]);
    show({ text: whole, start: at, end: at });
  };
  const undo = () => {
    const s = history.undo();
    if (s) show(s);
  };
  const redo = () => {
    const s = history.redo();
    if (s) show(s);
  };
  const undoRedo = useRef({ undo, redo });
  undoRedo.current = { undo, redo };

  // At once with the first drawing, so no key falls between the viewer and the editor.
  const begun = useRef(false);
  useLayoutEffect(() => {
    const el = area.current!;
    el.focus({ preventScroll: true });
    if (begun.current) return;
    begun.current = true;
    if (!start) return el.setSelectionRange(0, 0);
    scroller.current!.scrollTop = start.top;
    const from = offsetOf(lines, start.from);
    const to = offsetOf(lines, start.to);
    if (!start.keys.length) return select(from, to);
    const { text, at } = press(value, from, to, start.keys);
    history.record(text, [from, to], [at, at]);
    show({ text, start: at, end: at });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const el = area.current!;
    const on = (e: InputEvent) => {
      // The system's own Edit menu.
      if (e.inputType === 'historyUndo' || e.inputType === 'historyRedo') {
        e.preventDefault();
        return e.inputType === 'historyUndo' ? undoRedo.current.undo() : undoRedo.current.redo();
      }
      if (!composing.current) before.current = [el.selectionStart, el.selectionEnd];
    };
    el.addEventListener('beforeinput', on);
    return () => el.removeEventListener('beforeinput', on);
  }, []);

  const picked = () => {
    const el = area.current!;
    return el.value.slice(el.selectionStart, el.selectionEnd);
  };
  const copy = (then?: () => void) => void writeClipboard(picked()).then(then, showError);
  const withArea = (run: () => void) => () => {
    if (!area.current) return;
    area.current.focus({ preventScroll: true });
    run();
  };

  return (
    <div className="file-panel cv is-code cv-edit fade-in">
      <div className="cv-tabs">
        <span className="cv-tab" title={path}>
          <span className={`cv-dot lang-${lang.key}`} aria-hidden />
          {name}
          {dirty && <span className="cv-dirty" title="Unsaved changes" aria-label="Unsaved changes" />}
        </span>
        <span className="spacer" />
        <div className="cv-actions">{actions}</div>
      </div>
      <div className="cv-frame">
        <div
          className="cv-ed cv-scroll"
          ref={scroller}
          onMouseDown={(e) => {
            if (e.target !== e.currentTarget) return;
            // The empty space below the text belongs to the editor too.
            e.preventDefault();
            area.current?.focus();
          }}
          onContextMenu={(e) => {
            e.preventDefault();
            setMenu({ x: e.clientX, y: e.clientY });
          }}
        >
          <div className="cv-ed-ln" aria-hidden>
            {lines.map((_, i) => (
              <div key={i} className={caret === i + 1 ? 'on' : undefined}>
                {i + 1}
              </div>
            ))}
          </div>
          <div className="cv-ed-stack">
            <pre className="cv-ed-hl" aria-hidden>
              {toks.map((row, i) => (
                <div key={i} className={caret === i + 1 ? 'on' : undefined}>
                  {row.length && row.some((t) => t.t) ? row.map((t, k) => (t.t ? <span key={k} className={`tk-${t.k}`}>{t.t}</span> : null)) : ' '}
                </div>
              ))}
            </pre>
            <textarea
              ref={area}
              className="cv-ed-input"
              value={value}
              rows={1}
              cols={1}
              spellCheck={false}
              wrap="off"
              aria-label={`Edit ${name}`}
              onChange={(e) => {
                const el = e.currentTarget;
                if (!composing.current) history.record(el.value, before.current, [el.selectionStart, el.selectionEnd]);
                onChange(el.value);
                track(el);
              }}
              onCompositionStart={() => (composing.current = true)}
              onCompositionEnd={(e) => {
                const el = e.currentTarget;
                composing.current = false;
                history.record(el.value, before.current, [el.selectionStart, el.selectionEnd]);
              }}
              onSelect={(e) => track(e.currentTarget)}
              onKeyDown={(e) => {
                const key = e.key.toLowerCase();
                if (e.key === 'Tab' && !e.shiftKey) {
                  e.preventDefault();
                  insert(tabs ? '\t' : ' '.repeat(unit));
                  return;
                }
                if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
                const run = key === 's' ? onSave : key === 'y' || (key === 'z' && e.shiftKey) ? redo : key === 'z' ? undo : null;
                if (!run) return;
                e.preventDefault();
                run();
              }}
            />
          </div>
        </div>
      </div>
      <div className="cv-status">
        <span>{`Ln ${caret}`}</span>
        <span>{`${lines.length} lines`}</span>
        <span className="spacer" />
        <span>{formatBytes(new Blob([value]).size)}</span>
        <span>{crlf ? 'CRLF' : 'LF'}</span>
        <span>UTF-8</span>
        <span>{tabs ? 'Tab' : `${unit} spaces`}</span>
        <span className="cv-lang">{lang.name}</span>
      </div>
      {menu && (
        <EditMenu
          at={menu}
          onClose={() => setMenu(null)}
          actions={{
            undo: history.canUndo ? withArea(undo) : undefined,
            redo: history.canRedo ? withArea(redo) : undefined,
            cut: picked() ? () => copy(withArea(() => insert(''))) : undefined,
            copy: picked() ? () => copy() : undefined,
            paste: () => void readClipboard().then((text) => text && withArea(() => insert(text))(), showError),
            selectAll: withArea(() => area.current!.select()),
          }}
        />
      )}
    </div>
  );
}
