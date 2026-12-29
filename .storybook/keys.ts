import { isMac } from '../src/renderer/services/keys';

/** What to press for Find and for Replace. A release runs the stories on Windows and on a Mac, and each has its own keys. */
export const PRESS_FIND = isMac ? '{Meta>}f{/Meta}' : '{Control>}f{/Control}';
export const PRESS_REPLACE = isMac ? '{Meta>}{Alt>}[KeyF]{/Alt}{/Meta}' : '{Control>}h{/Control}';
