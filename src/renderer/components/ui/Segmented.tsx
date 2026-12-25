import type { ReactNode } from 'react';
import { rove } from './rove';

export interface SegmentedOption<T> {
  value: T;
  label: ReactNode;
  /** Names an option that shows only an icon. */
  name?: string;
  title?: string;
  disabled?: boolean;
}

interface SegmentedProps<T> {
  /** What is being chosen, for screen readers. */
  label: string;
  /** null: nothing is chosen. */
  value: T | null;
  options: SegmentedOption<T>[];
  /** Also called when the chosen option is clicked again. */
  onChange: (value: T) => void;
  /** sm: toolbars and list headers. */
  size?: 'sm' | 'md';
  /** Fills the width, in equal parts. */
  block?: boolean;
  disabled?: boolean;
  className?: string;
}

/** One of 2 to 4 short choices, or the same content shown another way. For different content use Tabs. */
export function Segmented<T extends string | number | boolean>({ label, value, options, onChange, size = 'md', block, disabled, className = '' }: SegmentedProps<T>) {
  const stop = options.some((o) => o.value === value) ? value : options.find((o) => !o.disabled)?.value;
  return (
    <div className={['ui-seg', size === 'sm' && 'ui-seg-sm', block && 'ui-seg-block', className].filter(Boolean).join(' ')} role="radiogroup" aria-label={label} onKeyDown={(e) => rove(e, 'radio', 'x')?.click()}>
      {options.map((o) => (
        <button key={String(o.value)} type="button" role="radio" aria-checked={o.value === value} aria-label={o.name} title={o.title ?? o.name} tabIndex={o.value === stop ? 0 : -1} disabled={disabled || o.disabled} onClick={() => onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}
