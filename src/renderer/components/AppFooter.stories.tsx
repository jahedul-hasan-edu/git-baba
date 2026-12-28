import { expect, fn, within } from 'storybook/test';
import { inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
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
    await userEvent.type(dialog.getByRole('searchbox', { name: 'Search shortcuts…' }), 'branch');
    await expect(dialog.getAllByRole('heading').length).toBeLessThan(before);
    await expect(dialog.queryByText(/No shortcut matches/)).toBeNull();
  },
});

export const Edition = meta.story({ render: () => <EditionDialog onClose={fn()} /> });

export const About = meta.story({ render: () => <AboutDialog onClose={fn()} onEdition={fn()} /> });
