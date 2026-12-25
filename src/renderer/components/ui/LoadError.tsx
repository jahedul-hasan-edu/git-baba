import type { ReactNode } from 'react';
import { toFriendly } from '../../services/api';
import { Button } from './Button';
import { Notice } from './Notice';

/** Something could not be loaded: says so (instead of looking empty) and tries again. */
export function LoadError({ what, error, onRetry }: { what: ReactNode; error: unknown; onRetry: () => void }) {
  return (
    <Notice
      tone="danger"
      action={
        <Button size="sm" onClick={onRetry}>
          Try again
        </Button>
      }
    >
      Could not load {what}. {toFriendly(error).message}
    </Notice>
  );
}
