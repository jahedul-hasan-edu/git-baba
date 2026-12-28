/** The font-size token for text drawn inside a box of its own size (avatars, logos). */
export function fontToken(px: number): string {
  return px <= 12.5 ? 'var(--fs-xs)' : px <= 25 ? 'var(--fs-sm)' : 'var(--fs-display)';
}
