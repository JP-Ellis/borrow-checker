/**
 * The specs the Svelte run collects. The Leptos run collects every spec, so a
 * listed one runs against both UIs. Add a page's specs when the page lands.
 */

/** Files in `web/`. */
export const SVELTE_WEB: readonly string[] = [
  'accounts-amount-currency.spec.ts',
  'accounts-dashboard.spec.ts',
  'accounts-edit-transaction.spec.ts',
  'accounts-layout.spec.ts',
  'accounts-period-dashboard.spec.ts',
  'accounts-period-view.spec.ts',
  'accounts-picker.spec.ts',
  'accounts-posting-mid-delete.spec.ts',
  'accounts-register-balance.spec.ts',
  'accounts-register-paging.spec.ts',
  'accounts-register-save-scroll.spec.ts',
  'accounts-register-state.spec.ts',
  'accounts-register.spec.ts',
  'accounts-sidebar-tree.spec.ts',
  'accounts-sidebar.spec.ts',
  'accounts-transaction-display.spec.ts',
  'conflict.spec.ts',
  'dashboard-global-filter.spec.ts',
  'delete-reverse.spec.ts',
  'editor.spec.ts',
  'harness.spec.ts',
  'import-flow.spec.ts',
  'import-mocked.spec.ts',
  'import-release.spec.ts',
  'load-failure.spec.ts',
  'navigation.spec.ts',
  'palette-autocomplete.spec.ts',
  'palette-catalog.spec.ts',
  'palette-chips.spec.ts',
  'palette-diagnostics.spec.ts',
  'palette-filter-builder.spec.ts',
  'palette-status-filter.spec.ts',
  'palette-values.spec.ts',
  'query-fields.spec.ts',
  'query-legs.spec.ts',
  'register-dto.spec.ts',
  'register-global-filter.spec.ts',
  'register-link.spec.ts',
  'register-refresh.spec.ts',
  'sparkline-global-filter.spec.ts',
  'stale-chunk.spec.ts',
  'tag-rename.spec.ts',
  'top-bar.spec.ts',
  'url-canonical.spec.ts',
  'url-state.spec.ts',
  'url-window.spec.ts',
];

/** Files in `qa/`. */
export const SVELTE_QA: readonly string[] = [
  'contrast.spec.ts',
  'discover.spec.ts',
  'layout.spec.ts',
  'reversal-detail.spec.ts',
  'sidebar-figures.spec.ts',
];
