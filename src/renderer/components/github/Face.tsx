/** A small, calm avatar: one initial on a soft tint of the person's colour. */
export function Face({ login, size = 20 }: { login: string; size?: number }) {
  const name = login.replace(/\[bot\]$/, '');
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return (
    <span className="prd2-av" style={{ width: size, height: size, fontSize: Math.round(size * 0.5), color: `hsl(${h} 70% 78%)`, background: `hsl(${h} 35% 26%)` }} title={login}>
      {(name[0] ?? '?').toUpperCase()}
    </span>
  );
}
