<script lang="ts">
import { onDestroy, onMount } from 'svelte';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import CommandPalette from '#lib/shell/CommandPalette.svelte';
import FilterChips from '#lib/shell/FilterChips.svelte';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { PaletteStore, providePalette } from '#lib/stores/palette.svelte.ts';
import { EMPTY_URL_STATE } from '#lib/url-state.ts';
import { CatalogHandle } from '#lib/wasm.ts';
import { goto } from '$app/navigation';
import { page } from '$app/state';

const catalog = new CatalogHandle({
  accounts: [
    { id: 'a1', path: ['Assets', 'BankA', 'Holiday'] },
    { id: 'a2', path: ['Assets', 'BankC', 'Offset', 'Holiday'] },
  ],
  tags: [{ id: 't1', path: ['groceries'] }],
  commodities: [],
  meta_keys: [],
  archived: [],
});
onDestroy(() => catalog.free());
provideCatalog({ snapshot: catalog, failed: false, refresh: () => {} });
providePalette(new PaletteStore());

const filter = provideFilter(
  new FilterStore(
    () => page.url,
    (url, history) => void goto(url, { replace: history === 'replace', reset: false }),
    FALLBACK_PERIOD_DEFAULTS,
  ),
);

/** One chip per kind of conjunct. The catalog lacks the last account. */
const QUERY =
  '(account:Assets:BankA:Holiday or account:Assets:BankC:Offset:Holiday) ' +
  'tag:groceries amazon date:>=2026-01-01 status:flagged status:unbalanced amount:>=100 ' +
  'account:Assets:Gone';

onMount(() => filter.set({ ...filter.current, query: QUERY }, 'replace'));
</script>

<div class="showcase">
  <FilterChips />
  <button type="button" onclick={() => filter.set(EMPTY_URL_STATE, 'push')}>clear all</button>
</div>
<CommandPalette />

<style lang="scss">
.showcase {
  padding: 24px;
  max-width: 600px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
</style>
