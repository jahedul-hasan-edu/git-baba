import { useEffect, useState } from 'react';
import { expect, fn, waitFor } from 'storybook/test';
import { expectLoader } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { useLoaderPhase, useTask, type Task } from '../services/loader';
import { AppLoader } from './AppLoader';

const ROWS = ['Validate the login form', 'Move the token check to the server', 'Fix the focus ring on tabs', 'Update the release notes', 'Merge branch main'];

/** The app with this running; `ends` stops it after so many ms. */
const running = (task: Task, ends?: number) =>
  function Render() {
    const [on, setOn] = useState(true);
    useEffect(() => {
      if (ends === undefined) return;
      const timer = setTimeout(() => setOn(false), ends);
      return () => clearTimeout(timer);
    }, []);
    useTask(on ? task : null);
    return (
      <div className="sb-window">
        <div className={`shell loader-${useLoaderPhase()}`}>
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
          <AppLoader />
        </div>
      </div>
    );
  };

const meta = preview.meta({
  component: AppLoader,
  tags: ['ai-generated'],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '420px' } } },
});

/** The action of a dialog, which stepped aside for it. */
export const DialogAction = meta.story({
  render: running({ text: 'Merging feature/login-form into main', dialog: true }),
  play: async ({ canvas, canvasElement }) => {
    await expectLoader(canvasElement, 'Merging feature/login-form into main');
    await expect(canvas.getByRole('status')).toBeVisible();
  },
});

export const DialogActionLight = DialogAction.extend({ globals: { theme: 'light' } });

export const DialogActionMidnight = DialogAction.extend({ globals: { theme: 'dark' } });

const stop = fn();

/** The ring in Baba's hand fills with the real progress. The button and Escape both stop the work. */
export const WithProgress = meta.story({
  beforeEach: () => void stop.mockClear(),
  render: running({ text: 'Cloning acme/beacon', progress: 0.42, stop: { label: 'Cancel clone', run: stop }, dialog: true }),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await expectLoader(canvasElement, 'Cloning acme/beacon');
    await userEvent.click(canvas.getByRole('button', { name: 'Cancel clone' }));
    await expect(stop).toHaveBeenCalledOnce();
    await userEvent.keyboard('{Escape}');
    await expect(stop).toHaveBeenCalledTimes(2);
  },
});

export const OpeningRepository = meta.story({
  render: running({ text: 'Opening harbor', done: 'Ready' }),
  play: async ({ canvasElement }) => {
    await expectLoader(canvasElement, 'Opening harbor');
  },
});

/** It says "Ready", then leaves. */
export const OpenedRepository = meta.story({
  render: running({ text: 'Opening harbor', done: 'Ready' }, 400),
  play: async ({ canvas, canvasElement }) => {
    await waitFor(() => expect(canvas.getByRole('status')).toHaveTextContent('Ready'), { timeout: 3000 });
    await waitFor(() => expect(canvasElement.querySelector('.app-loader')).toBeNull(), { timeout: 3000 });
  },
});

/** Work that ends within 200ms never shows it. */
export const QuickWork = meta.story({
  render: running({ text: 'Creating feature/login-form', dialog: true }, 50),
  play: async ({ canvasElement }) => {
    const seen: string[] = [];
    const watch = new MutationObserver(() => canvasElement.querySelector('.app-loader') && seen.push('loader'));
    watch.observe(canvasElement, { childList: true, subtree: true });
    await new Promise((done) => setTimeout(done, 500));
    watch.disconnect();
    await expect(seen).toEqual([]);
  },
});
