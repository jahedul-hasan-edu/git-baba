import { expect } from 'storybook/test';
import preview from '../../../.storybook/preview';
import { RepoOpening } from './RepoOpening';

const ROWS = ['Validate the login form', 'Move the token check to the server', 'Fix the focus ring on tabs', 'Update the release notes', 'Merge branch main'];

const meta = preview.meta({
  component: RepoOpening,
  tags: ['ai-generated'],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '420px' } } },
  args: { name: 'harbor' },
  decorators: [
    (Story, { args }) => (
      <div className="sb-window">
        <div className={`shell opening-${args.phase}`}>
          <div className="titlebar">Git Baba</div>
          <div className="app">
            <main className="main">
              <div className="content">
                <table className="list">
                  <tbody>
                    {ROWS.map((r) => (
                      <tr key={r}>
                        <td>{r}</td>
                        <td>octo-dev</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </main>
          </div>
          <Story />
        </div>
      </div>
    ),
  ],
});

export const Busy = meta.story({
  args: { phase: 'busy' },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole('status')).toHaveTextContent('Opening harbor');
  },
});

export const Done = meta.story({
  args: { phase: 'done' },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole('status')).toHaveTextContent('Ready');
  },
});

export const BusyLight = Busy.extend({ globals: { theme: 'light' } });

export const BusyMidnight = Busy.extend({ globals: { theme: 'dark' } });
