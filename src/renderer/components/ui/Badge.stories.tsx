import preview from '../../../../.storybook/preview';
import { PrStateBadge } from '../github/common';
import { Badge } from './Badge';

const meta = preview.meta({ component: Badge, tags: ['ai-generated'], args: { children: 'default' } });

export const Neutral = meta.story();

export const Ok = meta.story({ args: { tone: 'ok', children: 'Approved' } });

export const Warn = meta.story({ args: { tone: 'warn', children: 'Needs review' } });

export const Danger = meta.story({ args: { tone: 'danger', children: 'Changes requested' } });

export const Info = meta.story({ args: { tone: 'info', children: 'HEAD' } });

export const Count = meta.story({ args: { children: 3 } });

/** The one look for the state of a pull request. */
export const PullRequestStates = meta.story({
  render: () => (
    <div className="row">
      <PrStateBadge state="OPEN" />
      <PrStateBadge state="OPEN" isDraft />
      <PrStateBadge state="MERGED" />
      <PrStateBadge state="CLOSED" />
    </div>
  ),
});
