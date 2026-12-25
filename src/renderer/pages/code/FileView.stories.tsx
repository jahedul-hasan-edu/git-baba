import { expect, fn } from 'storybook/test';
import { inApp } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { CodeEditor, FileView } from './FileView';

const remove = fn().mockName('remove');

const meta = preview.meta({
  component: FileView,
  subcomponents: { CodeEditor },
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { file: { path: 'src/main.ts', hash: '4f2a91c07be1', content: "import { start } from './app';\n\nstart();\n", binary: false, truncated: false }, line: null, term: '', onLink: fn(), toolbar: null, menu: [{ icon: '🗑', label: 'Delete file…', danger: true, run: remove }] },
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    remove.mockClear();
    await userEvent.click(await canvas.findByRole('button', { name: 'More actions' }));
    await userEvent.click(await canvas.findByRole('menuitem', { name: 'Delete file…' }));
    await expect(remove).toHaveBeenCalledOnce();
    await expect(canvas.queryByRole('menu')).toBeNull();
  },
});

export const MarkdownFile = meta.story({ args: { file: { path: 'README.md', hash: '4f2a91c07be1', content: '# Harbor\n\nA desktop client for Git.\n', binary: false, truncated: false } } });

export const BinaryFile = meta.story({ args: { file: { path: 'dist/harbor.bin', hash: '4f2a91c07be1', content: '', binary: true, truncated: false } } });

export const Editing = meta.story({ render: () => <CodeEditor path="src/main.ts" value={"import { start } from './app';\n\nstart();\n"} onChange={fn()} onSave={fn()} dirty /> });
