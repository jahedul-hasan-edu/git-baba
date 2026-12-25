import { expect, waitFor } from 'storybook/test';

/** Checks that a button whose action is still running shows a spinner and keeps its label and width. */
export async function expectBusyAfter(button: HTMLElement, press: () => Promise<unknown>) {
  const { textContent, offsetWidth } = button;
  await press();
  await waitFor(() => expect(button).toHaveAttribute('aria-busy', 'true'));
  await expect(button).toBeDisabled();
  await expect(button.querySelector('.spinner')).toBeVisible();
  await expect(button).toHaveTextContent(textContent!.trim(), { normalizeWhitespace: false });
  await expect(Math.abs(button.offsetWidth - offsetWidth)).toBeLessThanOrEqual(1);
}
