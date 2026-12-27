import { loadWasm } from '#lib/wasm.ts';

export const ssr = false;

/**
 * A component can call `bc-wasm` freely. A page's own `load` runs beside this
 * one, so it awaits `parent()` first. A failure here shows `src/error.html`.
 */
export async function load(): Promise<void> {
  await loadWasm();
}
