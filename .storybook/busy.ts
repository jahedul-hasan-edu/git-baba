import { expect, waitFor } from 'storybook/test';

/** Checks that Baba stands in the middle of the app, that every dialog is out of sight, and that none has a Baba of its own. */
export async function expectLoader(body: HTMLElement, says?: string | RegExp) {
  const loader = await waitFor(() => {
    const found = body.querySelector<HTMLElement>('.app-loader.busy');
    expect(found).toBeVisible();
    return found!;
  });
  if (says) await expect(loader).toHaveTextContent(says);
  for (const dialog of body.querySelectorAll('[aria-modal="true"]')) {
    await expect(dialog).not.toBeVisible();
    await expect(dialog.querySelector('.ui-baba, .ui-baba-mini')).toBeNull();
  }
  return loader;
}

/**
 * Checks a button whose action is still running. On a page it shows Baba and keeps its label and width. In a dialog the
 * dialog steps aside, and Baba stands in the middle of the app and `says` what is going on.
 */
export async function expectBusyAfter(button: HTMLElement, press: () => Promise<unknown>, says?: string | RegExp) {
  // The button's width follows the font, so wait for it before measuring.
  await waitFor(() => expect(button.offsetWidth).toBeGreaterThan(0));
  await button.ownerDocument.fonts.ready;
  const { textContent, offsetWidth } = button;
  await press();
  await waitFor(() => expect(button).toHaveAttribute('aria-busy', 'true'));
  await expect(button).toBeDisabled();
  if (button.closest('[aria-modal="true"]')) {
    await expectLoader(button.ownerDocument.body, says);
    return;
  }
  await waitFor(() => expect(button.querySelector('.ui-baba-mini')).toBeVisible());
  await expect(button).toHaveTextContent(textContent!.trim(), { normalizeWhitespace: false });
  await expect(Math.abs(button.offsetWidth - offsetWidth)).toBeLessThanOrEqual(1);
}
