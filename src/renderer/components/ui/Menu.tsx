import { useEffect, useImperativeHandle, useRef, type ComponentProps, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { useMenuFit, useMenuFrom } from '../menuFit';
import { rove } from './rove';
import { Icon, type IconName } from './Icon';

interface MenuProps extends ComponentProps<'div'> {
  /** What the menu acts on, for screen readers. */
  label: string;
  /** Opens at this point of the window (right-click) and stays inside it. Without it the menu hangs under its button. */
  at?: { x: number; y: number };
  /** The button that opens it, for a menu in a bar or panel that would cut it off: it lies over the whole window, under the button or above it. */
  from?: RefObject<HTMLElement | null>;
  align?: 'left' | 'right';
  /** Opens above its button. */
  up?: boolean;
}

/** The one menu box. It takes the focus when it opens, so the arrow keys work at once. The caller closes it with useTopLayer. */
export function Menu({ label, at, from, align = 'right', up, className = '', ref, children, ...rest }: MenuProps) {
  const box = useRef<HTMLDivElement>(null);
  useImperativeHandle(ref, () => box.current!);
  useMenuFit(box, at?.x, at?.y);
  useMenuFrom(box, from, align);
  useEffect(() => {
    if (!box.current?.contains(document.activeElement)) box.current?.focus({ preventScroll: true });
  }, []);
  const menu = (
    <div
      onContextMenu={(e) => e.preventDefault()}
      {...rest}
      ref={box}
      role="menu"
      aria-label={label}
      tabIndex={-1}
      className={['ui-menu', at || from ? 'ui-menu-at' : align === 'left' && 'ui-menu-left', up && 'ui-menu-up', className].filter(Boolean).join(' ')}
      onKeyDown={(e) => {
        rest.onKeyDown?.(e);
        if (!e.defaultPrevented) rove(e, 'menuitem', 'y');
      }}
    >
      {children}
    </div>
  );
  return from ? createPortal(menu, document.body) : menu;
}

interface RowProps extends Omit<ComponentProps<'button'>, 'type' | 'role'> {
  icon?: ReactNode;
  /** A shortcut or a short value at the right end. */
  hint?: ReactNode;
  /** A second line, only where the label alone doesn't explain the choice. */
  note?: ReactNode;
}

function Row({ icon, hint, note, ticked, className = '', children, ...rest }: RowProps & { role: string; ticked?: boolean }) {
  return (
    <button {...rest} type="button" className={`ui-menu-item ${className}`}>
      {ticked !== undefined && (
        <span className="ui-menu-ico" aria-hidden>
          {ticked && <Icon name="ok" size={14} />}
        </span>
      )}
      {icon !== undefined && (
        <span className="ui-menu-ico" aria-hidden>
          {icon}
        </span>
      )}
      <span className="ui-menu-text">
        {children}
        {note && <small>{note}</small>}
      </span>
      {hint !== undefined && <span className="ui-menu-hint">{hint}</span>}
    </button>
  );
}

interface MenuItemProps extends RowProps {
  /** Destructive: last in the menu, after a divider. */
  danger?: boolean;
  /** Makes it a choice, with a tick when it is the current one. */
  checked?: boolean;
  /** For a list of open things: a × at the end of the row (also the middle mouse button) closes this one, and the menu stays open. */
  onRemove?: () => void;
  /** What × does, such as "Close harbor". */
  removeLabel?: string;
}

export function MenuItem({ danger, checked, onRemove, removeLabel, className = '', ...rest }: MenuItemProps) {
  const row = <Row onAuxClick={onRemove && ((e) => e.button === 1 && onRemove())} {...rest} role={checked === undefined ? 'menuitem' : 'menuitemradio'} aria-checked={checked} ticked={checked} className={danger ? `ui-menu-danger ${className}` : className} />;
  if (!onRemove) return row;
  return (
    <div className="ui-menu-row" role="none">
      {row}
      <button
        type="button"
        role="menuitem"
        className="ui-menu-x"
        title={removeLabel}
        aria-label={removeLabel}
        onClick={(e) => {
          e.stopPropagation();
          // The row is about to go: the menu keeps the focus, so the arrow keys still work.
          e.currentTarget.closest<HTMLElement>('[role="menu"]')?.focus({ preventScroll: true });
          onRemove();
        }}
      >
        ×
      </button>
    </div>
  );
}

/** The same row in a list to pick from (inside role="listbox"), often under a SearchField. */
export function OptionRow({ selected, ...rest }: RowProps & { selected: boolean }) {
  return <Row {...rest} role="option" aria-selected={selected} ticked={selected} />;
}

export const MenuSep = () => <div className="ui-menu-sep" role="separator" />;

/** Names the items under it. */
export const MenuTitle = ({ children }: { children: ReactNode }) => <div className="ui-menu-title">{children}</div>;

/** Up to three actions in one row, at the bottom of a dropdown to pick from (branches, repositories). */
export const MenuActions = ({ children }: { children: ReactNode }) => <div className="ui-menu-acts">{children}</div>;

export function MenuAction({ icon, children, ...rest }: Omit<ComponentProps<'button'>, 'type'> & { icon: IconName }) {
  return (
    <button {...rest} type="button">
      <Icon name={icon} size={14} /> {children}
    </button>
  );
}

/** What a right-click menu belongs to: the name, then one short fact. */
export const MenuHead = ({ name, children }: { name: ReactNode; children?: ReactNode }) => (
  <div className="ui-menu-head">
    <strong className="ellipsis">{name}</strong>
    {children && <span className="small muted ellipsis">{children}</span>}
  </div>
);
