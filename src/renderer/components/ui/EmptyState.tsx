import type { ReactNode } from 'react';

interface EmptyStateProps {
  icon?: ReactNode;
  /** One button that helps. */
  action?: ReactNode;
  /** Inside a card, a menu or a narrow list. */
  small?: boolean;
  className?: string;
  /** One line. */
  children: ReactNode;
}

/** There is nothing to show here. When something could not be loaded, use LoadError instead. */
export function EmptyState({ icon, action, small, className = '', children }: EmptyStateProps) {
  return (
    <div className={['ui-empty', small && 'ui-empty-sm', className].filter(Boolean).join(' ')}>
      {icon && (
        <span className="ui-empty-ico" aria-hidden>
          {icon}
        </span>
      )}
      <div>{children}</div>
      {action}
    </div>
  );
}
