import type { ReactNode } from 'react';
import { Icon } from './Icon';

export type NoticeTone = 'info' | 'ok' | 'warn' | 'danger';

const ICON = { info: 'info', ok: 'ok', warn: 'warn', danger: 'warn' } as const;

/**
 * A message that belongs to what is on screen: a warning in the dialog it is about, a hint above the list it
 * explains. It stays as long as it applies. Results of something that finished go to a toast instead.
 */
export function Notice({ tone = 'info', action, children }: { tone?: NoticeTone; action?: ReactNode; children: ReactNode }) {
  return (
    <div className={`ui-notice ui-notice-${tone}`} role={tone === 'warn' || tone === 'danger' ? 'alert' : 'status'}>
      <Icon name={ICON[tone]} />
      <div className="ui-notice-body">{children}</div>
      {action}
    </div>
  );
}
