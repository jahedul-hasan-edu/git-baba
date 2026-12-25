import type { Decorator } from '@storybook/react-vite';
import { Toasts } from '../src/renderer/components/ui/Toast';
import { useApp } from '../src/renderer/state/AppState';

/** Shows the app's toasts beside a story that reports its result through them. List it before `inApp`. */
export const withToasts: Decorator = (Story) => {
  const { toasts, dismissToast } = useApp();
  return (
    <>
      <Story />
      <Toasts items={toasts} onDismiss={dismissToast} />
    </>
  );
};
