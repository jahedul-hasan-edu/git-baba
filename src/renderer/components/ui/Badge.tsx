import type { ComponentProps } from 'react';

export type BadgeTone = 'neutral' | 'ok' | 'warn' | 'danger' | 'info';

/** A short status or a count. Its colour always has the same meaning as in a Notice. */
export function Badge({ tone = 'neutral', className = '', ...rest }: ComponentProps<'span'> & { tone?: BadgeTone }) {
  return <span {...rest} className={['ui-badge', tone !== 'neutral' && `ui-badge-${tone}`, className].filter(Boolean).join(' ')} />;
}
