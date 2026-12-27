/** The one place text becomes a number. Counts and dates only, never an amount. */

/** Reads a whole number, or `null` when `text` is anything else. */
export function parseInteger(text: string): number | null {
  if (!/^-?\d+$/.test(text)) return null;
  // biome-ignore lint/style/noRestrictedGlobals: the text is a whole number, and an unsafe one is refused.
  const value = Number(text);
  // biome-ignore lint/style/noRestrictedGlobals: as above.
  return Number.isSafeInteger(value) ? value : null;
}
