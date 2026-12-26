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

const scoped = (k: string, repo: string | null) => (repo ? `${k}@${repo}` : k);

/** `repo`: another repository than the one being shown, such as one that is about to open. */
export function prefGet(k: string, repo = current): string | null {
  const v = localStorage.getItem(scoped(k, repo));
  return v !== null || !repo ? v : localStorage.getItem(k);
}
export function prefSet(k: string, v: string, repo = current) {
  localStorage.setItem(scoped(k, repo), v);
}
export function prefRemove(k: string) {
  localStorage.removeItem(scoped(k, current));
}
