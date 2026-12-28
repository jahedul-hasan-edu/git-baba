import type { KeyboardEvent, RefObject } from 'react';
import { Button, IconButton } from '../../components/ui/Button';
import { Icon } from '../../components/ui/Icon';
import { SearchField } from '../../components/ui/SearchField';
import { isMac, shortcut } from '../../services/keys';
import type { FindState } from './findText';

interface FindBarProps {
  ref?: RefObject<HTMLDivElement | null>;
  queryField?: RefObject<HTMLInputElement | null>;
  intoField?: RefObject<HTMLInputElement | null>;
  state: FindState;
  count: number;
  /** The current match, from 0; -1 when the cursor is on none. */
  at: number;
  /** How many were just replaced at once. */
  done?: number | null;
  onChange: (part: Partial<FindState>) => void;
  onStep: (by: 1 | -1) => void;
  onClose: () => void;
  /** The file can be changed. */
  replace?: { one: () => void; all: () => void };
  onKeyDown?: (e: KeyboardEvent) => void;
}

const NEXT = isMac ? shortcut('Ctrl', 'G') : 'F3';
const PREVIOUS = isMac ? shortcut('Shift', 'Ctrl', 'G') : 'Shift+F3';

/** Finds and replaces text in the opened file. It sits over the code and pushes it down, so it never covers a match. */
export function FindBar({ ref, queryField, intoField, state, count, at, done = null, onChange, onStep, onClose, replace, onKeyDown }: FindBarProps) {
  const { query, caps, word, into } = state;
  const rows = !!replace && state.replace;
  const found = done !== null ? `${done} replaced` : !query ? '' : !count ? 'No results' : at < 0 ? `${count} found` : `${at + 1}/${count}`;
  const enter = (run: (e: KeyboardEvent) => void) => (e: KeyboardEvent) => {
    if (e.key !== 'Enter' || e.nativeEvent.isComposing) return;
    e.preventDefault();
    run(e);
  };
  return (
    <div className={`cv-find ${replace ? 'can-replace' : ''}`} ref={ref} role="search" aria-label="In this file" onKeyDown={onKeyDown}>
      {replace && (
        <IconButton label={rows ? 'Hide replace' : 'Show replace'} aria-expanded={rows} onClick={() => onChange({ replace: !rows })}>
          <span className={`rn-caret ${rows ? 'open' : ''}`} aria-hidden>
            ›
          </span>
        </IconButton>
      )}
      <SearchField bare className="cv-find-query" ref={queryField} value={query} onChange={(q) => onChange({ query: q })} label="Find" placeholder="Find" onKeyDown={enter((e) => onStep(e.shiftKey ? -1 : 1))}>
        <span className="cv-find-n" role="status">
          {found}
        </span>
      </SearchField>
      <div className="cv-find-acts">
        <IconButton label="Match case" aria-pressed={caps} onClick={() => onChange({ caps: !caps })}>
          Aa
        </IconButton>
        <IconButton label="Whole word" aria-pressed={word} onClick={() => onChange({ word: !word })}>
          <u>ab</u>
        </IconButton>
        <IconButton label={`Previous match (${PREVIOUS})`} disabled={!count} onClick={() => onStep(-1)}>
          <Icon name="up" size={14} />
        </IconButton>
        <IconButton label={`Next match (${NEXT})`} disabled={!count} onClick={() => onStep(1)}>
          <Icon name="down" size={14} />
        </IconButton>
      </div>
      <IconButton className="cv-find-x" label="Close (Esc)" onClick={onClose}>
        <Icon name="close" size={14} />
      </IconButton>
      {rows && (
        <>
          <input
            ref={intoField}
            className="cv-find-into"
            value={into}
            onChange={(e) => onChange({ into: e.target.value })}
            aria-label="Replace with"
            placeholder="Replace with"
            spellCheck={false}
            onKeyDown={enter((e) => (e.ctrlKey || e.metaKey ? replace.all : replace.one)())}
          />
          <div className="cv-find-acts cv-find-run">
            <Button size="sm" disabled={!count} onClick={replace.one} title={`Replace this one (${isMac ? '↩' : 'Enter'})`}>
              Replace
            </Button>
            <Button size="sm" disabled={!count} onClick={replace.all} title={`Replace all in this file (${shortcut('Ctrl', isMac ? '↩' : 'Enter')})`}>
              Replace all
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
