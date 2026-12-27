/**
 * The specs the Svelte run collects. The Leptos run collects every spec, so a
 * listed one runs against both UIs. Add a page's specs when the page lands.
 */

/** Files in `web/`. */
export const SVELTE_WEB: readonly string[] = [
  'accounts-sidebar.spec.ts',
  'harness.spec.ts',
  'import-flow.spec.ts',
  'import-mocked.spec.ts',
  'import-release.spec.ts',
  'load-failure.spec.ts',
  'navigation.spec.ts',
  'stale-chunk.spec.ts',
  'top-bar.spec.ts',
  'url-canonical.spec.ts',
];

/** Files in `qa/`. */
export const SVELTE_QA: readonly string[] = [
  'contrast.spec.ts',
  'discover.spec.ts',
  'layout.spec.ts',
  'sidebar-figures.spec.ts',
];
