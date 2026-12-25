import { expect, fn } from 'storybook/test';
import preview from '../../../.storybook/preview';
import { Markdown } from './Markdown';

const readme = `# harbor

The login service of **Acme**. Read the [setup guide](docs/setup.md) first.

- [x] Email and password
- [ ] Passkeys

> Run the tests before you push.

\`\`\`sh
npm test
\`\`\`

| Command | What it does |
| --- | --- |
| \`npm run dev\` | Starts the server |
`;

const meta = preview.meta({
  component: Markdown,
  tags: ['ai-generated'],
  args: { source: readme, onLink: fn() },
});

/** Links are handed over; the document never moves the app's window. */
export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByText('setup guide'));
    await expect(args.onLink).toHaveBeenCalledWith('docs/setup.md');
  },
});

/** An image that can't be loaded keeps its place and its description. */
export const MissingImage = meta.story({
  args: { source: 'The flow:\n\n![Login flow](docs/flow.png)', image: async () => null },
  play: async ({ canvas }) => {
    await expect(await canvas.findByTitle('docs/flow.png')).toHaveTextContent('Login flow');
  },
});
