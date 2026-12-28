export const isMac = typeof navigator !== 'undefined' && /mac/i.test(navigator.platform);

/** Shortcut names as this system writes them: Ctrl+F here, ⌘F on a Mac. */
export const keyName = (key: string) => (isMac ? ({ Ctrl: '⌘', Alt: '⌥', Shift: '⇧' }[key] ?? key) : key);
export const shortcut = (...keys: string[]) => keys.map(keyName).join(isMac ? '' : '+');

/** What replaces something, which has other keys on a Mac: ⌘H hides the app there. */
export const REPLACE_KEYS = isMac ? ['Alt', 'Ctrl', 'F'] : ['Ctrl', 'H'];
