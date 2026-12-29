import { call } from './api';

/** All the text on the clipboard, with "\n" line ends. The window may not read the clipboard itself; Rust does. */
export const readClipboard = async (): Promise<string> => (await call('app:clipboardText')).text.replace(/\r\n?/g, '\n');

/** Puts text on the clipboard, with the line ends other programs on this computer expect. */
export const writeClipboard = (text: string): Promise<void> => navigator.clipboard.writeText(onClipboard(text));

export const onClipboard = (text: string) => (navigator.userAgent.includes('Windows') ? text.replace(/\r?\n/g, '\r\n') : text);
