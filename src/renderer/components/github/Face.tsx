/** The one avatar look used across pull requests, actions and history: one initial on a soft tint of the person's colour. */
export function faceColors(who: string): { color: string; background: string } {
  const name = who.replace(/\[bot\]$/, '');
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return { color: `hsl(${h} 70% 78%)`, background: `hsl(${h} 35% 26%)` };
}

export function faceInitial(who: string): string {
  return (who.replace(/\[bot\]$/, '').trim()[0] ?? '?').toUpperCase();
}

export function Face({ login, size = 20, title }: { login: string; size?: number; title?: string }) {
  return (
    <span className="prd2-av" style={{ width: size, height: size, fontSize: Math.round(size * 0.5), ...faceColors(login) }} title={title ?? login}>
      {faceInitial(login)}
    </span>
  );
}
