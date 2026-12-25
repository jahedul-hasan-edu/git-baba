import preview from '../../../../.storybook/preview';
import { Button } from './Button';
import { EmptyState } from './EmptyState';

const meta = preview.meta({ component: EmptyState, tags: ['ai-generated'], args: { children: 'No open pull requests' } });

export const LineOnly = meta.story();

export const WithIcon = meta.story({ args: { icon: '⇄' } });

export const WithAction = meta.story({ args: { icon: '⇄', children: 'Nothing matches these filters', action: <Button>Reset filters</Button> } });

/** Inside a card, a menu or a narrow list. */
export const Small = meta.story({ args: { small: true, children: 'No branch matches “logn”' } });
