import type { KeyboardEvent } from 'react';

/**
 * Arrow keys move between the items of one control, which stays a single Tab stop. Returns the item that got focus.
 * Menus ('y') also use Home and End; on toggles and tabs those keys keep scrolling the page.
 */
export function rove(e: KeyboardEvent<HTMLElement>, role: 'radio' | 'tab' | 'menuitem' | 'option', axis: 'x' | 'y'): HTMLElement | null {
  if (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return null;
  const typing = (e.target as HTMLElement).tagName === 'INPUT';
  const [prev, next] = axis === 'x' ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown'];
  const ends = axis === 'y' && !typing && (e.key === 'Home' || e.key === 'End');
  if (e.key !== prev && e.key !== next && !ends) return null;
  const items = [...e.currentTarget.querySelectorAll<HTMLElement>(`[role^="${role}"]:not(:disabled)`)];
  if (!items.length) return null;
  const at = items.indexOf(document.activeElement as HTMLElement);
  const to = e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : e.key === next ? (at + 1) % items.length : (at <= 0 ? items.length : at) - 1;
  e.preventDefault();
  e.stopPropagation();
  items[to].focus();
  return items[to];
}
