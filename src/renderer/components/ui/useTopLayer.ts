import { useEffect, useLayoutEffect, useRef, type RefObject } from 'react';

type Ref = RefObject<HTMLElement | null>;

interface Layer {
  refs: Ref[];
  dismiss: () => void;
  modal: boolean;
  /** When it was opened, compared with the others. */
  order: number;
  /** Where the focus was when it opened; the nearest one that still exists gets it back. */
  openers: Element[];
}

interface Options {
  /** A dialog: Tab stays inside, clicks outside do nothing, and everything under it is out of reach. */
  modal?: boolean;
}

/** Everything that is open over the page, in the order it was opened. Only the last one reacts to keys. */
const layers: Layer[] = [];
let opened = 0;

const holds = (layer: Layer, node: Node | null) => !!node && layer.refs.some((r) => r.current?.contains(node));

const FOCUSABLE = 'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), summary, [tabindex]:not([tabindex="-1"])';

/** Tab skips the unticked radios of a group that has a ticked one. */
const skipped = (el: HTMLElement, root: HTMLElement) =>
  el instanceof HTMLInputElement && el.type === 'radio' && !el.checked && !!el.name && !!root.querySelector(`input[type="radio"][name="${CSS.escape(el.name)}"]:checked`);

/** Tab goes round inside the dialog instead of leaving it. */
function keepTabInside(e: KeyboardEvent, root: HTMLElement) {
  const items = [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.tabIndex >= 0 && el.getClientRects().length > 0 && !skipped(el, root));
  const at = document.activeElement;
  const first = items[0] ?? root;
  const last = items[items.length - 1] ?? root;
  const leaving = !root.contains(at) || (e.shiftKey ? at === first || at === root : at === last);
  if (!leaving) return;
  e.preventDefault();
  (e.shiftKey ? last : first).focus();
}

function onKeyDown(e: KeyboardEvent) {
  const top = layers[layers.length - 1];
  if (!top || e.defaultPrevented || e.isComposing) return;
  if (e.key === 'Escape') {
    e.preventDefault();
    // Nothing under the top layer hears this Escape.
    e.stopImmediatePropagation();
    top.dismiss();
  } else if (e.key === 'Tab' && top.modal && top.refs[0]?.current) keepTabInside(e, top.refs[0].current);
}

function onMouseDown(e: MouseEvent) {
  const target = e.target as Node;
  // From the top down: close each menu the click missed, and stop at the layer it hit.
  for (const layer of [...layers].reverse()) {
    if (layer.modal || holds(layer, target)) return;
    layer.dismiss();
  }
}

// Registered once and before any component's own listeners, so the top layer always answers first.
if (typeof window !== 'undefined') {
  window.addEventListener('keydown', onKeyDown);
  window.addEventListener('mousedown', onMouseDown);
}

/** True while a dialog is open (page shortcuts stay quiet then). */
export const dialogOpen = () => layers.some((l) => l.modal);

/** True while anything is open over the page: a dialog, menu or popover. */
export const layerOpen = () => layers.length > 0;

/** True while nothing is open over this part (for its own keys). */
export const isTopLayer = (ref: Ref) => !!ref.current && layers[layers.length - 1]?.refs[0]?.current === ref.current;

/**
 * One rule for everything that opens over the page: Escape closes only the top one, a click outside closes
 * menus but never dialogs, and focus goes back to where it was. `refs` are the parts that count as inside
 * (for a menu: the menu and the button that opens it; for a dialog: its box).
 */
export function useTopLayer(open: boolean, onDismiss: () => void, refs: Ref | Ref[], { modal = false }: Options = {}) {
  const layer = useRef<Layer>({ refs: [], dismiss: onDismiss, modal, order: 0, openers: [] });
  const wasOpen = useRef(false);

  // Noted while opening: before anything inside takes the focus, and parents before the layers inside them.
  if (open && !wasOpen.current) {
    const at = typeof document === 'undefined' ? null : document.activeElement;
    // Opened from a menu item: that item is about to go, so remember what opened the menu too.
    const menu = layers.find((l) => holds(l, at));
    layer.current.openers = at && at !== document.body ? [at, ...(menu?.openers ?? [])] : [];
    layer.current.order = ++opened;
  }
  wasOpen.current = open;

  useLayoutEffect(() => {
    layer.current.refs = Array.isArray(refs) ? refs : [refs];
    layer.current.dismiss = onDismiss;
  });

  useEffect(() => {
    if (!open) return;
    const me = layer.current;
    layers.push(me);
    layers.sort((a, b) => a.order - b.order);
    return () => {
      layers.splice(layers.indexOf(me), 1);
      // Only when closing took the focused element away: a click elsewhere or the next dialog keeps its focus.
      if (document.activeElement && document.activeElement !== document.body) return;
      const back = me.openers.find((el) => el.isConnected);
      if (back instanceof HTMLElement) back.focus({ preventScroll: true });
    };
  }, [open]);
}
