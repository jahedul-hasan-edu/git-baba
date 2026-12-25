import { useRef, useState, type ReactNode } from 'react';
import { useTopLayer } from '../ui/useTopLayer';
import { Menu, MenuItem } from '../ui/Menu';

/** Dropdown pills ("Status • Open ⌄") with a checklist menu, used by the Pull requests and Actions lists. */

export function Pill({ label, value, tone, plain, alignRight, children }: { label: string; value: string | null; tone?: string; plain?: boolean; alignRight?: boolean; children: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useTopLayer(open, () => setOpen(false), ref);
  return (
    <div className="prd2-pill-wrap" ref={ref}>
      <button className={`prd2-pill ${plain ? 'plain' : ''} ${value ? 'set' : ''} ${open ? 'open' : ''}`} onClick={() => setOpen((o) => !o)} aria-haspopup="menu" aria-expanded={open}>
        <span className="prd2-pill-k">{label}</span>
        {value ? (
          <>
            {!plain && <i className={`prd2-tone t-${tone ?? ''}`} />}
            <strong>{value}</strong>
          </>
        ) : (
          <span className="prd2-pill-any">Any</span>
        )}
        {!plain && (
          <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <path d="M2.5 3.8 5 6.3l2.5-2.5" />
          </svg>
        )}
      </button>
      {open && (
        <Menu label={label} align={alignRight ? 'right' : 'left'}>
          {children(() => setOpen(false))}
        </Menu>
      )}
    </div>
  );
}

export function PillItem({ on, tone, count, onClick, children }: { on?: boolean; tone?: string; count?: number; onClick: () => void; children: ReactNode }) {
  return (
    <MenuItem checked={!!on} icon={tone && <i className={`prd2-tone t-${tone}`} />} hint={count} onClick={onClick}>
      {children}
    </MenuItem>
  );
}

