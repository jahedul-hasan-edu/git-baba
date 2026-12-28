import { useLayoutEffect, type RefObject } from 'react';

const GAP = 8;

/**
 * Places a fixed-position menu at (x, y) and keeps it entirely inside the window: it shifts left/up when it
 * would cross the right/bottom edge, and when it is taller than the window it gets the window's height and
 * scrolls, with soft fades at the edges that still have items beyond them (`.can-up` / `.can-down`).
 */
/** Menus never cover the custom title bar (window controls live there). */
function topLimit() {
  const bar = document.querySelector('.titlebar');
  return (bar ? bar.getBoundingClientRect().bottom : 0) + GAP;
}

export function fitMenu(el: HTMLElement, x: number, y: number) {
  const top = topLimit();
  el.style.maxHeight = `${window.innerHeight - top - GAP}px`;
  // offset sizes: unaffected by the opening animation's transform.
  const w = el.offsetWidth;
  const h = el.offsetHeight;
  el.style.left = `${Math.max(GAP, Math.min(x, window.innerWidth - w - GAP))}px`;
  el.style.top = `${Math.max(top, Math.min(y, window.innerHeight - h - GAP))}px`;
  markScroll(el);
}

/** Places a menu at its button: under it, or above it when there is no room below. */
function fitMenuTo(el: HTMLElement, button: HTMLElement, align: 'left' | 'right') {
  const b = button.getBoundingClientRect();
  const under = b.bottom + 4;
  const fits = under + el.offsetHeight + GAP <= window.innerHeight;
  fitMenu(el, align === 'left' ? b.left : b.right - el.offsetWidth, fits ? under : b.top - 4 - el.offsetHeight);
}

/** Toggles the edge fades of a scrolling menu. */
export function markScroll(el: HTMLElement) {
  const scrolls = el.scrollHeight > el.clientHeight + 1;
  el.classList.toggle('can-up', scrolls && el.scrollTop > 2);
  el.classList.toggle('can-down', scrolls && el.scrollTop + el.clientHeight < el.scrollHeight - 2);
}

/** Hook form of {@link fitMenu}; refits when the position or `deps` change and tracks scrolling. */
export function useMenuFit(ref: RefObject<HTMLElement | null>, x: number | undefined, y: number | undefined, deps: unknown[] = []) {
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || x === undefined || y === undefined) return;
    fitMenu(el, x, y);
    const onScroll = () => markScroll(el);
    el.addEventListener('scroll', onScroll, { passive: true });
    return () => el.removeEventListener('scroll', onScroll);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ref, x, y, ...deps]);
}

/** Hook form of {@link fitMenuTo}; stays at the button when the window changes size. */
export function useMenuFrom(ref: RefObject<HTMLElement | null>, from: RefObject<HTMLElement | null> | undefined, align: 'left' | 'right') {
  // Every render: the items may have changed.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || !from) return;
    const fit = () => from.current && fitMenuTo(el, from.current, align);
    const onScroll = () => markScroll(el);
    fit();
    window.addEventListener('resize', fit);
    el.addEventListener('scroll', onScroll, { passive: true });
    return () => {
      window.removeEventListener('resize', fit);
      el.removeEventListener('scroll', onScroll);
    };
  });
}

/**
 * Places a submenu next to its row: to the right of the parent menu, or to the left when there is no room,
 * aligned with the row and pulled up so it never runs past the bottom of the window (scrolling if needed).
 */
export function fitSubmenu(sub: HTMLElement, row: HTMLElement, menu: HTMLElement) {
  const m = menu.getBoundingClientRect();
  const it = row.getBoundingClientRect();
  const top = topLimit();
  sub.style.maxHeight = `${window.innerHeight - top - GAP}px`;
  const sw = sub.offsetWidth;
  const sh = sub.offsetHeight;
  const right = m.right + 4;
  const left = right + sw + GAP <= window.innerWidth ? right : Math.max(GAP, m.left - 4 - sw);
  sub.style.left = `${left}px`;
  sub.style.top = `${Math.max(top, Math.min(it.top - 5, window.innerHeight - sh - GAP))}px`;
  markScroll(sub);
}
