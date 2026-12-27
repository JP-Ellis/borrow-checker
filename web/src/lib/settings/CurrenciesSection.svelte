<script lang="ts">
import { onDestroy } from 'svelte';
import { call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useCatalog } from '#lib/stores/catalog.svelte.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import Currencies from './Currencies.svelte';
import { CurrencyDrafts } from './currency-drafts.svelte.ts';

/** Loads the currency registry and writes its edits. */
const catalog = useCatalog();
const shared = useCurrencies();
const toasts = useToasts();
const writes = useWriteEpoch();

const currencies = resource(
  () => 'list_currencies' as const,
  async (command) => (await call(command)).value,
);

let mounted = true;
onDestroy(() => {
  mounted = false;
});

const drafts = new CurrencyDrafts(() => currencies.value ?? [], {
  written: () => {
    currencies.refetch();
    shared.refresh();
    // A filter's `$` can now mean another currency.
    catalog.refresh();
    writes.bump();
  },
  failed: (message) => {
    if (!mounted) toasts.pushSticky('error', message);
  },
});
</script>

<Currencies {currencies} {drafts} />
