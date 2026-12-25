import type { ReactNode } from 'react';
import type { WorkflowStep } from '../../shared/types';
import { ErrorPanel } from './ErrorPanel';
import { BabaMini } from './ui/Baba';
import { Icon } from './ui/Icon';

const ICON: Record<WorkflowStep['status'], ReactNode> = {
  pending: <Icon name="dot" />,
  running: <BabaMini />,
  done: <Icon name="ok" />,
  failed: <Icon name="close" />,
  skipped: '–',
};

/** Vertical list of workflow steps with status, details and the error of a failed step. */
export function WorkflowSteps({ steps, onReviewAuth }: { steps: WorkflowStep[]; onReviewAuth?: () => void }) {
  return (
    <div className="wf-steps">
      {steps.map((s) => (
        <div key={s.id} className={`wf-step ${s.status}`}>
          <span className="wf-icon">{ICON[s.status]}</span>
          <div className="grow">
            <div className="wf-label">
              {s.label}
              {s.status === 'skipped' && <span className="muted small"> (not needed)</span>}
            </div>
            {s.detail && <div className="small muted">{s.detail}</div>}
            {s.error && (
              <div className="mt">
                <ErrorPanel error={s.error} onAction={(a) => a === 'review-auth' && onReviewAuth?.()} available={onReviewAuth ? ['review-auth'] : []} />
              </div>
            )}
          </div>
        </div>
      ))}
    </div>
  );
}
