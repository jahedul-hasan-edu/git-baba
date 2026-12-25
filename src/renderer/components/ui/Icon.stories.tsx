import { expect } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Button, IconButton } from './Button';
import { Icon, ICON_NAMES } from './Icon';

const meta = preview.meta({ component: Icon, tags: ['ai-generated'], args: { name: 'branch' } });

export const Default = meta.story();

/** The only difference between a favorite and any other repository. */
export const Filled = meta.story({ args: { name: 'star', filled: true } });

/** Next to text it is 14px; in a small button it always is. */
export const WithText = meta.story({
  render: () => (
    <div className="row">
      <span>
        <Icon name="branch" size={14} /> feature/login-form
      </span>
      <Button icon={<Icon name="copy" />}>Copy path</Button>
      <Button size="sm" icon={<Icon name="copy" />}>
        Copy path
      </Button>
      <IconButton label="Copy path">
        <Icon name="copy" />
      </IconButton>
    </div>
  ),
  play: async ({ canvas }) => {
    const width = (el: Element) => el.querySelector('svg')!.getBoundingClientRect().width;
    const [normal, small, only] = canvas.getAllByRole('button', { name: 'Copy path' });
    await expect([width(normal), width(small), width(only)]).toEqual([16, 14, 14]);
  },
});

/** Every icon there is: pick one here before drawing another. */
export const All = meta.story({
  render: () => (
    <div className="row wrap">
      {ICON_NAMES.map((name) => (
        <span key={name} className="row">
          <Icon name={name} /> {name}
        </span>
      ))}
    </div>
  ),
});
