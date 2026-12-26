import { definePreview } from '@storybook/react-vite'
import addonA11y from '@storybook/addon-a11y';
import addonDocs from '@storybook/addon-docs';
import { configure, sb } from 'storybook/test';
// The app's own look, in the order src/renderer/main.tsx loads it.
import '@fontsource-variable/inter/wght.css';
import '../src/renderer/styles/tokens.css';
import '../src/renderer/styles.css';
import '../src/renderer/styles/ui.css';
import './preview.css';
import { resetLoader } from '../src/renderer/services/loader';
import { THEMES } from '../src/renderer/services/theme';
import { backend } from './backend';

// Stories have no Rust backend: `call` answers with the data each story gives it (see backend.ts).
// @ts-expect-error Storybook needs the file extension here
sb.mock(import('../src/renderer/services/api.ts'), { spy: true });

// On a busy machine, such as the one that builds a release, a story needs longer to draw.
configure({ asyncUtilTimeout: 3000 });

export default definePreview({
  addons: [addonA11y(), addonDocs()],
  tags: ['autodocs'],
  parameters: {
    controls: {
      matchers: {
       color: /(background|color)$/i,
       date: /Date$/i,
      },
    },
    backgrounds: {
      options: {
        page: { name: 'Page', value: 'var(--bg)' },
        panel: { name: 'Panel', value: 'var(--bg-2)' },
        raised: { name: 'Raised', value: 'var(--bg-3)' },
      },
    },
  },
  globalTypes: {
    theme: {
      description: 'App theme',
      toolbar: {
        title: 'Theme',
        icon: 'paintbrush',
        items: THEMES.filter((t) => t.id !== 'system').map((t) => ({ value: t.id, title: t.label })),
        dynamicTitle: true,
      },
    },
  },
  initialGlobals: { theme: 'default', backgrounds: { value: 'page' } },
  beforeEach: () => {
    // View preferences a story saved must not reach the next one.
    for (const key of Object.keys(localStorage)) if (key.startsWith('gb.')) localStorage.removeItem(key);
    resetLoader();
    backend({});
  },
  decorators: [
    (Story, { globals }) => {
      const root = document.documentElement;
      if (globals.theme === 'default') delete root.dataset.theme;
      else root.dataset.theme = globals.theme;
      return <Story />;
    },
  ],
});
