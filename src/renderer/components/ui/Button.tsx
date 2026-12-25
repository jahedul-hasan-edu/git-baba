import type { ComponentProps, ReactNode } from 'react';

type Variant = 'main' | 'neutral' | 'quiet' | 'danger';
type Size = 'sm' | 'md';

interface ButtonProps extends ComponentProps<'button'> {
  /** main: the one main action of a view or dialog. quiet: row and toolbar actions. */
  variant?: Variant;
  size?: Size;
  /** With `danger`: the final button of a danger dialog. */
  solid?: boolean;
  /** The action is running: a spinner takes the icon's place and the button can't be pressed. */
  busy?: boolean;
  icon?: ReactNode;
}

const look = (variant: Variant, size: Size, solid?: boolean, extra = '') =>
  ['ui-btn', variant !== 'neutral' && `ui-btn-${variant}`, solid && 'ui-btn-solid', size === 'sm' && 'ui-btn-sm', extra].filter(Boolean).join(' ');

export function Button({ variant = 'neutral', size = 'md', solid, busy, icon, className, disabled, type = 'button', children, ...rest }: ButtonProps) {
  return (
    <button {...rest} type={type} className={look(variant, size, solid, className)} disabled={disabled || busy} aria-busy={busy || undefined}>
      {busy ? <span className="spinner" aria-hidden /> : icon}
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
