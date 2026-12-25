import preview from '../../../../.storybook/preview';
import { Button } from './Button';
import { Notice } from './Notice';

const meta = preview.meta({ component: Notice, tags: ['ai-generated'] });

export const Info = meta.story({ args: { children: 'This branch is only on this computer.' } });

export const Ok = meta.story({ args: { tone: 'ok', children: 'main is up to date with origin/main.' } });

export const Warn = meta.story({ args: { tone: 'warn', children: 'You have 3 uncommitted changes.', action: <Button size="sm">Stash</Button> } });

export const Danger = meta.story({ args: { tone: 'danger', children: 'These edits can’t be brought back.' } });
