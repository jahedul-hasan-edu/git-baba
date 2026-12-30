import { expect, fn, mocked, within } from 'storybook/test';
import { backend, inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { call } from '../services/api';
import { AboutDialog, AppFooter, EditionDialog, ShortcutsDialog } from './AppFooter';

const meta = preview.meta({
  component: AppFooter,
  subcomponents: { ShortcutsDialog, AboutDialog, EditionDialog },
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '560px' } } },
});

/** The terminal belongs to a repository, so its button is there only while one is open. */
export const StatusBar = meta.story({
  play: async ({ canvas }) => {
    const terminal = await canvas.findByRole('button', { name: 'Terminal' });
    const logs = canvas.getByRole('button', { name: 'Logs' });
    await expect(terminal.compareDocumentPosition(logs) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  },
});

export const Shortcuts = meta.story({
  render: () => <ShortcutsDialog onClose={fn()} />,
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Keyboard shortcuts' }));
    const before = dialog.getAllByRole('heading').length;
    // The → key is drawn as a key; the arrow in "Drag → branch" isn't.
    await expect(dialog.getAllByText('→').map((el) => el.tagName)).toEqual(['SPAN', 'KBD']);
    await userEvent.type(dialog.getByRole('searchbox', { name: 'Search shortcuts…' }), 'branch');
    await expect(dialog.getAllByRole('heading').length).toBeLessThan(before);
    await expect(dialog.queryByText(/No shortcut matches/)).toBeNull();
  },
});

export const Edition = meta.story({ render: () => <EditionDialog onClose={fn()} /> });

/** The author and the repository open in the browser, by mouse or keyboard. */
export const About = meta.story({
  beforeEach: () => backend({ 'shell:openExternal': undefined }),
  render: () => <AboutDialog onClose={fn()} onEdition={fn()} />,
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'About Git Baba' }));
    await userEvent.click(dialog.getByRole('link', { name: 'Jahedul hasan' }));
    await expect(mocked(call)).toHaveBeenLastCalledWith('shell:openExternal', { url: 'https://github.com/jahedul-hasan-edu' });
    await userEvent.tab();
    await expect(dialog.getByRole('link', { name: 'jahedul-hasan-edu/git-baba' })).toHaveFocus();
    await userEvent.keyboard('{Enter}');
    await expect(mocked(call)).toHaveBeenLastCalledWith('shell:openExternal', { url: 'https://github.com/jahedul-hasan-edu/git-baba' });
  },
});
