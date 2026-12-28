import { useImperativeHandle, useRef, type ComponentProps, type ReactNode } from 'react';
import { Icon } from './Icon';

interface SearchFieldProps extends Omit<ComponentProps<'input'>, 'value' | 'onChange' | 'type'> {
  value: string;
  onChange: (value: string) => void;
  /** Its name for screen readers. Without it the placeholder is used. */
  label?: string;
  /** In a narrow bar that says what it is: without the icon and ×. Escape still clears it. */
  bare?: boolean;
  /** At the right end: a shortcut key, a count or a small button. */
  children?: ReactNode;
}

/** Filters what is on screen or searches for more. Escape clears it first; only then does it close what it is in. */
export function SearchField({ value, onChange, label, bare, children, className = '', ref, onKeyDown, disabled, placeholder, ...rest }: SearchFieldProps) {
  const box = useRef<HTMLInputElement>(null);
  useImperativeHandle(ref, () => box.current!);
  return (
    <div className={`ui-search ${className}`}>
      {!bare && <Icon name="search" size={14} />}
      <input
        spellCheck={false}
        {...rest}
        type="search"
        ref={box}
        value={value}
        disabled={disabled}
        placeholder={placeholder}
        aria-label={label ?? placeholder}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          onKeyDown?.(e);
          if (e.defaultPrevented || e.key !== 'Escape' || !value) return;
          e.preventDefault();
          e.stopPropagation();
          onChange('');
        }}
      />
      {value && !disabled && !bare && (
        <button
          type="button"
          className="ui-search-x"
          title="Clear"
          aria-label="Clear"
          onClick={() => {
            onChange('');
            box.current?.focus();
          }}
        >
          <Icon name="close" size={14} />
        </button>
      )}
      {children}
    </div>
  );
}
