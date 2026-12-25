import { expect, waitFor } from 'storybook/test';
import { ghContext } from '../../../../.storybook/github';
import preview from '../../../../.storybook/preview';
import { RoleCard } from './RoleCard';

const meta = preview.meta({
  component: RoleCard,
  tags: ['ai-generated'],
  args: { ctx: ghContext },
});

export const Closed = meta.story();

/** Each step tells what that role allows. */
export const ComparingRoles = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByTitle(/^Admin:/));
    await waitFor(() => expect(canvas.getByText('(above your role)')).toBeVisible());
    await expect(canvas.getByRole('button', { name: /Your role/ })).toHaveAttribute('aria-expanded', 'true');
  },
});
