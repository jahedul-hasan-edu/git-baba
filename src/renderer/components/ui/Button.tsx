import type { ComponentProps, ReactNode } from 'react';

type Variant = 'main' | 'neutral' | 'quiet' | 'danger';
type Size = 'sm' | 'md';

interface ButtonProps extends ComponentProps<'button'> {
  /** main: the one main action of a view or dialog. quiet: row and toolbar actions. */
  variant?: Variant;
  size?: Size;
  /** With `danger`: the final button of a danger dialog. */
  solid?: boolean;
  /** The action is running: a spinner takes the icon's place, or some of the side padding when there is no icon. Keep the same label, so the button keeps its width. */
  busy?: boolean;
  icon?: ReactNode;
}

const look = (variant: Variant, size: Size, solid?: boolean, extra = '') =>
  ['ui-btn', variant !== 'neutral' && `ui-btn-${variant}`, solid && 'ui-btn-solid', size === 'sm' && 'ui-btn-sm', extra].filter(Boolean).join(' ');

/** Shows a spinner on top of its content, which keeps its size and its name for screen readers. */
export function Busy({ on, children }: { on?: boolean; children: ReactNode }) {
  if (!on) return children;
  return (
    <span className="ui-busy">
      <span>{children}</span>
      <span className="spinner" aria-hidden />
    </span>
  );
}

export function Button({ variant = 'neutral', size = 'md', solid, busy, icon, className = '', disabled, type = 'button', children, ...rest }: ButtonProps) {
  return (
    <button {...rest} type={type} className={look(variant, size, solid, busy && !icon ? `ui-btn-tight ${className}` : className)} disabled={disabled || busy} aria-busy={busy || undefined}>
      {icon ? (
        <span className="ui-btn-lead" aria-hidden>
          <Busy on={busy}>{icon}</Busy>
        </span>
      ) : (
        busy && <span className="spinner" aria-hidden />
      )}
      {children}
    </button>
  );
}

interface IconButtonProps extends Omit<ButtonProps, 'solid' | 'icon' | 'busy' | 'title' | 'aria-label'> {
  /** Names the button for screen readers and in its tooltip. */
  label: string;
}

export function IconButton({ label, variant = 'quiet', size = 'sm', className = '', type = 'button', children, ...rest }: IconButtonProps) {
  return (
    <button {...rest} type={type} className={look(variant, size, false, `ui-btn-icon ${className}`)} title={label} aria-label={label}>
      {children}
    </button>
  );
}
