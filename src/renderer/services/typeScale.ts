/** The font-size token for text drawn inside a box of its own size (avatars, logos). */
export function fontToken(px: number): string {
  return px <= 12.5 ? 'var(--fs-xs)' : px <= 25 ? 'var(--fs-sm)' : 'var(--fs-display)';
}

/** Sizes the diff focus view steps through (A+ / A−). It is reading text, so it may grow past the interface size. */
const CODE_SIZES = [12, 13, 14, 16, 18];

/** The next larger / smaller code size. */
export function stepFont(px: number, dir: 1 | -1): number {
  const at = CODE_SIZES.findIndex((s) => s >= px);
  const i = (at === -1 ? CODE_SIZES.length - 1 : at) + dir;
  return CODE_SIZES[Math.max(0, Math.min(CODE_SIZES.length - 1, i))];
}
