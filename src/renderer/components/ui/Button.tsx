import type { ComponentProps, ReactNode } from 'react';
import { useTask } from '../../services/loader';
import { BabaMini } from './Baba';
import { useDialog } from './dialog';

type Variant = 'main' | 'neutral' | 'quiet' | 'danger';
type Size = 'sm' | 'md';

interface ButtonProps extends ComponentProps<'button'> {
  /** main: the one main action of a view or dialog. quiet: row and toolbar actions. */
  variant?: Variant;
  size?: Size;
  /** With `danger`: the final button of a danger dialog. */
  solid?: boolean;
  /**
   * The action is running: Baba takes the icon's place, or some of the side padding when there is no icon. Keep the
   * same label, so the button keeps its width. In a dialog the dialog steps aside, and Baba stands in the middle of the app.
   */
  busy?: boolean;
  icon?: ReactNode;
}

const look = (variant: Variant, size: Size, solid?: boolean, extra = '') =>
  ['ui-btn', variant !== 'neutral' && `ui-btn-${variant}`, solid && 'ui-btn-solid', size === 'sm' && 'ui-btn-sm', extra].filter(Boolean).join(' ');

/** Work that a button in a dialog started belongs to the app's loader. True when it is shown there. */
function useAside(busy?: boolean) {
  const inDialog = !!useDialog();
  useTask(busy && inDialog ? { dialog: true } : null);
  return inDialog;
}

/** Shows Baba on top of its content, which keeps its size and its name for screen readers. In a dialog: see Button. */
export function Busy({ on, children }: { on?: boolean; children: ReactNode }) {
  const aside = useAside(on);
  if (!on || aside) return children;
  return (
    <span className="ui-busy">
      <span>{children}</span>
      <BabaMini />
    </span>
  );
}

export function Button({ variant = 'neutral', size = 'md', solid, busy, icon, className = '', disabled, type = 'button', children, ...rest }: ButtonProps) {
  const baba = !useAside(busy) && busy;
  return (
    <button {...rest} type={type} className={look(variant, size, solid, baba && !icon ? `ui-btn-tight ${className}` : className)} disabled={disabled || busy} aria-busy={busy || undefined}>
      {icon ? (
        <span className="ui-btn-lead" aria-hidden>
          <Busy on={baba}>{icon}</Busy>
        </span>
      ) : (
        baba && <BabaMini />
      )}
      {children}
    </button>
  );
}

interface IconButtonProps extends Omit<ButtonProps, 'solid' | 'icon' | 'busy' | 'title' | 'aria-label'> {
  /** Names the button for screen readers and in its tooltip. */
  label: string;
  /** A circle with a border: the buttons in a panel's top bar. */
  round?: boolean;
}

export function IconButton({ label, variant = 'quiet', size = 'sm', round, className = '', type = 'button', children, ...rest }: IconButtonProps) {
  return (
    <button {...rest} type={type} className={look(variant, size, false, `ui-btn-icon ${round ? 'ui-btn-round ' : ''}${className}`)} title={label} aria-label={label}>
      {children}
    </button>
  );
}
