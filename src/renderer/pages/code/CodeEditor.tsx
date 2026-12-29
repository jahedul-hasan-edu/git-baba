import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { readClipboard, writeClipboard } from '../../services/clipboard';
import { useApp } from '../../state/AppState';
import { MiddleText } from '../../components/ui/MiddleText';
import { EditMenu } from './EditMenu';
import { FindBar } from './FindBar';
import { replaceMatches } from './findText';
import { formatBytes, indentUnit } from './FileView';
import { langFor, tokenize, type Tok } from './syntax';
import { TextHistory, type Snapshot } from './textHistory';
import { offsetOf, press, type EditStart } from './textSpots';
import { useFind } from './useFind';

const ROW_H = 20;

/** One coloured line. It is drawn again only when it changed: a large file has many. */
const Line = memo(function Line({ toks, on }: { toks: Tok[]; on: boolean }) {
  return <div className={on ? 'on' : undefined}>{toks.some((t) => t.t) ? toks.map((t, k) => (t.t ? <span key={k} className={`tk-${t.k}`}>{t.t}</span> : null)) : ' '}</div>;
});

/**
 * Editor that looks exactly like the read-only viewer: the same panel, tab, line numbers, colours and status bar.
 * The coloured code is drawn underneath; a transparent textarea with the same font and metrics sits on top, so
 * typing, selection and the caret behave natively. Tab indents with the file's own unit; Ctrl+S saves, Ctrl+F finds.
 */
export function CodeEditor({ path, value, onChange, onSave, dirty = false, actions, start }: { path: string; value: string; onChange: (v: string) => void; onSave: () => void; dirty?: boolean; actions?: ReactNode; /** Goes on where the viewer was: same place, with the keys that started the editing. */ start?: EditStart }) {
  const { showError } = useApp();
  const area = useRef<HTMLTextAreaElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const code = useRef<HTMLPreElement>(null);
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

  const track = (el: HTMLTextAreaElement) => {
    setCaret(el.value.slice(0, el.selectionStart).split('\n').length);
    find.cursor(el.selectionStart, el.selectionEnd);
  };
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

  const drawn = useRef(value);
  useLayoutEffect(() => {
    if (composing.current || drawn.current === value) return;
    drawn.current = value;
    // Another text from outside, such as the file read again: what was typed before does not fit it.
    if (history.text !== value) setHistory(new TextHistory(value));
    if (next.current) select(...next.current);
    next.current = null;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value]);

  // After the text above is in place, so a match is selected last.
  const find = useFind({
    lines,
    drawn: toks,
    panel,
    scroller,
    picked: () => ({ start: area.current!.selectionStart, end: area.current!.selectionEnd }),
    show: (m) => {
      area.current!.setSelectionRange(m.start, m.end);
      track(area.current!);
    },
    row: (line) => code.current?.children[line],
    onClosed: () => area.current?.focus({ preventScroll: true }),
    canReplace: true,
    start: start?.find && { state: start.find.state, pos: offsetOf(lines, start.from) },
  });
  /** Ctrl+Z in the bar takes back a replacement made there, not what was typed in its fields. */
  const justReplaced = useRef(false);
  const replaceOne = () => {
    const m = find.matches[find.at];
    if (!m) return find.step(1);
    area.current!.setSelectionRange(m.start, m.end);
    insert(find.state.into);
    justReplaced.current = true;
    find.replaced(m.start + find.state.into.length);
  };
  const replaceAll = () => {
    const n = find.matches.length;
    if (!n) return;
    const el = area.current!;
    const { text, moved } = replaceMatches(el.value, find.matches, find.state.into);
    const at = moved(el.selectionStart);
    history.record(text, [el.selectionStart, el.selectionEnd], [at, at]);
    show({ text, start: at, end: at });
    justReplaced.current = true;
    find.replaced(at, { count: n, text });
  };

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
    if (!find.open) el.focus({ preventScroll: true });
    if (begun.current) return;
    begun.current = true;
    if (!start) return el.setSelectionRange(0, 0);
    scroller.current!.scrollTop = start.top;
    const from = offsetOf(lines, start.from);
    const to = offsetOf(lines, start.to);
    if (start.find) {
      el.setSelectionRange(from, to);
      return start.find.run === 'all' ? replaceAll() : replaceOne();
    }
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

  // Kept while something else changes, such as the search: a large file has many lines.
  const numbers = useMemo(
    () =>
      lines.map((_, i) => (
        <div key={i} className={caret === i + 1 ? 'on' : undefined}>
          {i + 1}
        </div>
      )),
    [lines, caret],
  );
  const coloured = useMemo(
    () =>
      toks.map((row, i) => <Line key={i} toks={row} on={caret === i + 1} />),
    [toks, caret],
  );

  /** Save, undo and redo. */
  const keyAction = (e: React.KeyboardEvent) => {
    const key = e.key.toLowerCase();
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return null;
    return key === 's' ? onSave : key === 'y' || (key === 'z' && e.shiftKey) ? redo : key === 'z' ? undo : null;
  };

  return (
    <div className="file-panel cv is-code cv-edit fade-in" ref={panel}>
      <div className="cv-tabs">
        <span className="cv-tab" title={path}>
          <span className={`cv-dot lang-${lang.key}`} aria-hidden />
          <MiddleText text={name} />
          {dirty && <span className="cv-dirty" title="Unsaved changes" aria-label="Unsaved changes" />}
        </span>
        <span className="spacer" />
        <div className="cv-actions">{actions}</div>
      </div>
      {find.open && (
        <FindBar
          {...find.bar}
          replace={{ one: replaceOne, all: replaceAll }}
          onChange={(part) => {
            justReplaced.current = false;
            find.bar.onChange(part);
          }}
          onKeyDown={(e) => {
            const run = keyAction(e);
            // What was typed in the fields has the browser's own undo.
            if (!run || (run !== onSave && e.target instanceof HTMLInputElement && !justReplaced.current)) return;
            e.preventDefault();
            run();
          }}
        />
      )}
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
            {numbers}
          </div>
          <div className="cv-ed-stack">
            <pre className="cv-ed-hl" ref={code} aria-hidden>
              {coloured}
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
                if (e.key === 'Tab' && !e.shiftKey) {
                  e.preventDefault();
                  insert(tabs ? '\t' : ' '.repeat(unit));
                  return;
                }
                const run = keyAction(e);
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
            find: () => find.openBar(false),
            replace: () => find.openBar(true),
          }}
        />
      )}
    </div>
  );
}
