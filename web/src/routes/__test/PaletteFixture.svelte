<script lang="ts">
import { onDestroy, untrack } from 'svelte';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import CommandPalette from '#lib/shell/CommandPalette.svelte';
import FilterChips from '#lib/shell/FilterChips.svelte';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { PaletteStore, providePalette } from '#lib/stores/palette.svelte.ts';
import { CatalogHandle } from '#lib/wasm.ts';
import { goto } from '$app/navigation';
import { page } from '$app/state';

/** The palette opened on `text` over a fixed catalog. A commit shows as chips. */
interface Props {
  text: string;
  /** Leaves the catalog unloaded, as after a failed fetch. */
  withoutCatalog?: boolean;
}

const { text, withoutCatalog = false }: Props = $props();

const catalog = new CatalogHandle({
  accounts: [
    { id: 'a1', path: ['Assets', 'BankA', 'Holiday'] },
    { id: 'a2', path: ['Assets', 'BankC', 'Offset', 'Holiday'] },
    {
      id: 'a3',
      path: ['Expenses', 'Travel', 'Accommodation and Holiday Parks', 'Holiday Rentals'],
    },
  ],
  tags: [{ id: 't1', path: ['me'] }],
  commodities: [],
  meta_keys: [
    { key: 'payee', ty: 'text', mismatched: 0 },
    { key: 'odometer', ty: 'number', mismatched: 1 },
  ],
  archived: [],
});
onDestroy(() => catalog.free());
untrack(() =>
  provideCatalog({
    snapshot: withoutCatalog ? null : catalog,
    failed: withoutCatalog,
    refresh: () => {},
  }),
);
provideFilter(
  new FilterStore(
    () => page.url,
    (url, history) => void goto(url, { replace: history === 'replace', reset: false }),
    FALLBACK_PERIOD_DEFAULTS,
  ),
);

const palette = providePalette(new PaletteStore());
const open = () => palette.editQuery(text);
untrack(open);
</script>

<div class="showcase">
  <FilterChips />
  <button type="button" onclick={open}>open the palette</button>
</div>
<CommandPalette />

<style lang="scss">
.showcase {
  padding: 24px;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 16px;
}
</style>
