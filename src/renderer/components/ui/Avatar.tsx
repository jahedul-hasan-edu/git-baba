/** The same name always gets the same colour, on every screen. */
function tint(name: string) {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return { color: `hsl(${h} 70% 78%)`, background: `hsl(${h} 35% 26%)` };
}

interface AvatarProps {
  /** The account or author; a bot looks like the account it is named after. */
  name: string | null | undefined;
  /** 20 in rows, 28 next to two lines of text, 40 for the person a page or dialog is about. */
  size?: 20 | 28 | 40;
  /** Tooltip; the name when left out. */
  title?: string;
  className?: string;
}

/** A person: one initial on a soft tint. */
export function Avatar({ name, size = 20, title, className = '' }: AvatarProps) {
  const who = (name ?? '').replace(/\[bot\]$/, '').trim() || '?';
  return (
    <span className={`ui-avatar ui-avatar-${size} ${className}`} style={tint(who)} title={title ?? name ?? undefined}>
      {who[0].toUpperCase()}
    </span>
  );
}
