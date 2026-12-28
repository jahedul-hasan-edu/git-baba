import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { MiddleText } from './MiddleText';

export interface Crumb {
  label: string;
  icon?: ReactNode;
  /** Shown on hover. The label when left out. */
  title?: string;
  /** Goes there. The last crumb is where you are, so it isn't used there. */
  onClick?: () => void;
}

/**
 * Where you are and the way back: the one breadcrumb of the app. It takes the free width of its row.
 * When that is too narrow, the crumbs after the first fold into "…", which goes to the last one folded.
 */
export function Breadcrumb({ items }: { items: Crumb[] }) {
  const nav = useRef<HTMLElement>(null);
  const path = items.map((c) => c.label).join('/');
  const [fold, setFold] = useState({ path, count: 0 });
  const count = fold.path === path ? Math.min(fold.count, items.length - 2) : 0;

  // One more folds until the rest fits. This happens before anything is painted.
  useLayoutEffect(() => {
    const el = nav.current!;
    if (el.scrollWidth > el.clientWidth && count < items.length - 2) setFold({ path, count: count + 1 });
  });
  // Another width: start again with all of them.
  useEffect(() => {
    let width = nav.current!.clientWidth;
    const watch = new ResizeObserver(() => {
      const now = nav.current?.clientWidth ?? width;
      if (now !== width) setFold({ path: '', count: 0 });
      width = now;
    });
    watch.observe(nav.current!);
    return () => watch.disconnect();
  }, []);

  const folded = items.slice(1, 1 + count);
  const shown = count > 0 ? [items[0], { label: '…', title: folded.map((c) => c.label).join(' / '), onClick: folded[count - 1].onClick }, ...items.slice(1 + count)] : items;
  return (
    <nav ref={nav} className="ui-crumbs" aria-label="Breadcrumb">
      {shown.map((c, i) =>
        i === shown.length - 1 ? (
          <span key={i} className="ui-crumb" aria-current="page" title={c.title ?? c.label}>
            {c.icon}
            <MiddleText text={c.label} />
          </span>
        ) : (
          <button key={i} className="ui-crumb" onClick={c.onClick} title={c.title ?? c.label}>
            {c.icon}
            <MiddleText text={c.label} />
          </button>
        ),
      )}
    </nav>
  );
}
