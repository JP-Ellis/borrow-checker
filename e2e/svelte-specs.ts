/**
 * The specs the Svelte run collects. The Leptos run collects every spec, so a
 * listed one runs against both UIs. Add a page's specs when the page lands.
 */

/** Files in `web/`. */
export const SVELTE_WEB: readonly string[] = ['harness.spec.ts', 'load-failure.spec.ts'];

/** Files in `qa/`; `discover.spec.ts` must join with the first of them. */
export const SVELTE_QA: readonly string[] = [];
