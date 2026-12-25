import type { ReactNode } from 'react';
import { rove } from './rove';

export interface TabItem<T> {
  id: T;
  label: ReactNode;
  count?: number;
  /** A dot on the count: something on this tab needs a look. */
  mark?: 'ok' | 'warn' | 'danger';
}

interface TabsProps<T> {
  /** What the tabs belong to, for screen readers. */
  label: string;
  value: T;
  items: TabItem<T>[];
  onChange: (id: T) => void;
  /** Tools at the right end of the row. */
  children?: ReactNode;
  className?: string;
}

/** Different content in the same place. For the same content shown another way use Segmented. */
export function Tabs<T extends string>({ label, value, items, onChange, children, className = '' }: TabsProps<T>) {
  return (
    <div className={`ui-tabs ${className}`}>
      <div className="ui-tabs-list" role="tablist" aria-label={label} onKeyDown={(e) => rove(e, 'tab', 'x')?.click()}>
        {items.map((t) => (
          <button key={t.id} type="button" role="tab" aria-selected={t.id === value} tabIndex={t.id === value ? 0 : -1} onClick={() => onChange(t.id)}>
            {t.label}
            {t.count !== undefined && <span className="ui-badge">{t.count}</span>}
            {t.mark && <i className={`ui-dot ui-dot-${t.mark}`} aria-hidden />}
          </button>
        ))}
      </div>
      {children}
    </div>
  );
}
