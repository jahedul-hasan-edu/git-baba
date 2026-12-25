import { createContext, useContext } from 'react';

/** What a dialog tells the parts inside it. */
export interface Dialog {
  /** Closes it. */
  close: () => void;
  /** It has been on screen. Until then its first load keeps it out of sight. */
  shown: () => boolean;
  /** Keeps it out of sight until the returned function is called. */
  hold: () => () => void;
}

export const DialogContext = createContext<Dialog | null>(null);

/** The dialog this component is in, or null. Baba never shows inside one: see `Loading` and `Button`. */
export const useDialog = () => useContext(DialogContext);
