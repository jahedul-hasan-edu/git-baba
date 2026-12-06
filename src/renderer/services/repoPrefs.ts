/**
 * View preferences that belong to one repository (expanded sections, layouts, modes, widths…). Every repository keeps
 * its own; a repository with none yet starts from the last app-wide value (the pre-per-repo setting), if any.
 */
let current: string | null = null;

/** The repository being shown: set before its view renders. */
export function setPrefsRepo(id: string | null) {
  current = id;
}
export const prefsRepo = () => current;

const scoped = (k: string) => (current ? `${k}@${current}` : k);

export function prefGet(k: string): string | null {
  const v = localStorage.getItem(scoped(k));
  return v !== null || !current ? v : localStorage.getItem(k);
}
export function prefSet(k: string, v: string) {
  localStorage.setItem(scoped(k), v);
}
export function prefRemove(k: string) {
  localStorage.removeItem(scoped(k));
}
