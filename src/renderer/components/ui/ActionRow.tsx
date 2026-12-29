import type { ComponentProps, ReactNode } from 'react';
import { Icon } from './Icon';

interface Props extends Omit<ComponentProps<'button'>, 'title' | 'className' | 'children' | 'type'> {
  icon: ReactNode;
  title: string;
  /** What it does, in a few words. While it is disabled: why. */
  note: ReactNode;
  badge?: ReactNode;
  /** main: the one to recommend. */
  variant?: 'neutral' | 'main';
  /** lg: the choices of a dialog. */
  size?: 'md' | 'lg';
  /** In place of the arrow, such as its shortcut. */
  end?: ReactNode;
}

/** One of a few big choices under each other, inside `ui-actions`. A click runs it: there is nothing to select first. */
export function ActionRow({ icon, title, note, badge, variant = 'neutral', size = 'md', end, disabled, ...rest }: Props) {
  return (
    <button {...rest} type="button" disabled={disabled} className={['ui-action', size === 'lg' && 'ui-action-lg', variant === 'main' && 'ui-action-main'].filter(Boolean).join(' ')}>
      <span className="ui-action-icon" aria-hidden>
        {icon}
      </span>
      <span className="ui-action-text">
        <span className="ui-action-title">
          {title} {badge}
        </span>
        <span className="ui-action-note">{note}</span>
      </span>
      {end ?? (
        <span className="ui-action-end" aria-hidden>
          {disabled ? <Icon name="lock" size={14} /> : '›'}
        </span>
      )}
    </button>
  );
}
