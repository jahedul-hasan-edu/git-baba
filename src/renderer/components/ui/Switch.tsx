import type { ComponentProps } from 'react';

interface SwitchProps extends Omit<ComponentProps<'input'>, 'type' | 'role' | 'size'> {
  /** For a choice that has consequences when it is on. */
  tone?: 'warn' | 'danger';
}

/** A setting that applies at once. Put it in the <label> that names it; a choice that is sent with a form is a checkbox. */
export function Switch({ tone, className = '', ...rest }: SwitchProps) {
  return <input {...rest} type="checkbox" role="switch" className={['ui-switch', tone && `ui-switch-${tone}`, className].filter(Boolean).join(' ')} />;
}
