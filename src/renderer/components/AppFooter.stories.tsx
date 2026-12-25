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

export const StatusBar = meta.story();

export const Shortcuts = meta.story({
  render: () => <ShortcutsDialog onClose={fn()} />,
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Keyboard Shortcuts' }));
    const before = dialog.getAllByRole('heading').length;
    await userEvent.type(dialog.getByRole('searchbox', { name: 'Search shortcuts…' }), 'branch');
    await expect(dialog.getAllByRole('heading').length).toBeLessThan(before);
    await expect(dialog.queryByText(/No shortcut matches/)).toBeNull();
  },
});

export const Edition = meta.story({ render: () => <EditionDialog onClose={fn()} /> });

export const About = meta.story({ render: () => <AboutDialog onClose={fn()} onEdition={fn()} /> });
