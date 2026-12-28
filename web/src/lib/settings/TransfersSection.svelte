<script lang="ts">
import { onDestroy } from 'svelte';
import { call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useCatalog } from '#lib/stores/catalog.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import Transfers from './Transfers.svelte';
import { TransferReview } from './transfer-review.svelte.ts';

/** Loads the suggested transfers and merges them. */

const catalog = useCatalog();
const toasts = useToasts();
const writes = useWriteEpoch();

const suggestions = resource(
  () => ({ writes: writes.value }),
  async () => (await call('suggest_transfers')).value,
);

let mounted = true;
onDestroy(() => {
  mounted = false;
});

const review = new TransferReview(() => suggestions.value, {
  changed: () => {
    // The epoch reloads the suggestions here and the registers elsewhere.
    writes.bump();
    catalog.refresh();
  },
  failed: (message) => {
    if (!mounted) toasts.pushSticky('error', message);
  },
  toasts,
});
</script>

<Transfers
  {suggestions}
  {review}
  onrefresh={() => {
    review.reset();
    suggestions.refetch();
  }}
/>
