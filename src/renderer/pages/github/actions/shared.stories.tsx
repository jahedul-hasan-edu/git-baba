import { expect } from 'storybook/test';
import { backend, inApp } from '../../../../../.storybook/backend';
import preview from '../../../../../.storybook/preview';
import { RunIcon, TagChip } from './shared';

const meta = preview.meta({
  component: RunIcon,
  subcomponents: { TagChip },
  tags: ['ai-generated'],
  args: { status: 'completed', conclusion: 'success' },
});

/** Every state a run can be in; each one says its name. */
export const States = meta.story({
  render: () => (
    <div className="row">
      <RunIcon status="queued" conclusion={null} />
      <RunIcon status="in_progress" conclusion={null} />
      <RunIcon status="waiting" conclusion={null} />
      <RunIcon status="completed" conclusion="success" />
      <RunIcon status="completed" conclusion="failure" />
      <RunIcon status="completed" conclusion="cancelled" />
      <RunIcon status="completed" conclusion="skipped" />
    </div>
  ),
  play: async ({ canvas }) => {
    for (const name of ['Queued', 'In progress', 'Waiting', 'Success', 'Failed', 'Cancelled', 'Skipped']) await expect(canvas.getByLabelText(name)).toBeInTheDocument();
  },
});

/** A click copies the tag's name. */
export const Tag = meta.story({
  decorators: [inApp],
  beforeEach: () => backend({ 'app:copyText': undefined }),
  render: () => <TagChip name="v2.3.0" />,
  play: async ({ canvas, userEvent }) => {
    const chip = await canvas.findByRole('button', { name: /v2\.3\.0/ });
    await userEvent.click(chip);
    await expect(await canvas.findByText('copied')).toBeInTheDocument();
  },
});
