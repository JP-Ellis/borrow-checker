/** `bc-wasm`: the logic that must give the server's answer. */
import init from './wasm/bc_wasm.js';

export * from './wasm/bc_wasm.js';

let ready: Promise<void> | undefined;

/**
 * Loads the module, which every other export here needs first.
 *
 * It tries once. SvelteKit repeats a failed root `load` to render an error
 * page, and a second attempt that succeeded would hide the first failure.
 */
export function loadWasm(): Promise<void> {
  ready ??= init().then(() => undefined);
  return ready;
}
