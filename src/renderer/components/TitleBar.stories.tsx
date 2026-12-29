import { expect, mocked } from 'storybook/test';
import { backend, inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { call } from '../services/api';
import { TitleBar } from './TitleBar';

/** The bar draws its own window buttons only in the app's window, which it knows by this. */
const appWindow = () => {
  Object.assign(window, { __TAURI_INTERNALS__: {} });
  return () => void Reflect.deleteProperty(window, '__TAURI_INTERNALS__');
};

/** What the window does with the pointer here: the nearest element that says so decides. */
function region(el: Element | null): string {
  if (!el) return 'none';
  const own = getComputedStyle(el).getPropertyValue('-webkit-app-region');
  return own === 'drag' || own === 'no-drag' ? own : region(el.parentElement);
}

const meta = preview.meta({
  component: TitleBar,
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  beforeEach: () => {
    backend({ 'app:menus': ['file', 'help'], 'app:titleBar': undefined, 'app:window': undefined, 'app:menuPopup': undefined });
    return appWindow();
  },
});

/** The bar moves the window. Its menus and window buttons don't, so they can show hover and press. */
export const WindowButtons = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await expect(region(canvasElement.querySelector('.titlebar'))).toBe('drag');
    await expect(region(await canvas.findByRole('menuitem', { name: 'File' }))).toBe('no-drag');
    for (const [name, action] of [['Minimize', 'minimize'], ['Maximize', 'maximize'], ['Close', 'close']] as const) {
      const button = canvas.getByRole('button', { name });
      await expect(region(button)).toBe('no-drag');
      await userEvent.click(button);
      await expect(mocked(call)).toHaveBeenLastCalledWith('app:window', { action });
    }
  },
});

/** On a Mac the bar leaves room on the left and has no logo. */
export const Mac = meta.story({
  beforeEach: () => backend({ 'app:info': { version: '1.0.0', platform: 'darwin', gitVersion: '2.47.0', encryptionAvailable: true }, 'app:menus': ['file', 'help'], 'app:titleBar': undefined }),
  play: async ({ canvas, canvasElement }) => {
    await canvas.findByRole('menuitem', { name: 'File' });
    await expect(canvasElement.querySelector('.titlebar')).toHaveClass('mac');
    await expect(canvasElement.querySelector('.tb-logo')).toBeNull();
  },
});
