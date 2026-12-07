import { useCallback, useEffect, useState } from 'react';
import { call } from './api';

/** The folder GitHub App private keys are read from. Only the path is kept; keys are never saved. */
const KEY = 'gb.appKeyFolder';
const EVENT = 'gb:app-key-folder';
const read = () => {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
};

export interface KeyFile {
  fileName: string;
  path: string;
  /** When the key file was created (or last changed, where creation is not recorded). */
  createdAt?: string;
}

export function useAppKeyFolder() {
  const [folder, setFolder] = useState<string | null>(read);
  const [files, setFiles] = useState<KeyFile[] | null>(null);
  const [exists, setExists] = useState(true);

  const reload = useCallback(() => {
    const f = read();
    setFolder(f);
    if (!f) return setFiles([]);
    void call('github:listKeyFolder', { folder: f })
      .then((r) => (setExists(r.exists), setFiles(r.files)))
      .catch(() => (setExists(false), setFiles([])));
  }, []);

  useEffect(() => {
    reload();
    window.addEventListener(EVENT, reload);
    window.addEventListener('focus', reload);
    return () => {
      window.removeEventListener(EVENT, reload);
      window.removeEventListener('focus', reload);
    };
  }, [reload]);

  const pick = useCallback(async () => {
    const p = await call('github:pickKeyFolder');
    if (!p) return;
    try {
      localStorage.setItem(KEY, p);
    } catch {
      /* not remembered */
    }
    window.dispatchEvent(new Event(EVENT));
  }, []);

  return { folder, files, exists, pick, reload };
}
