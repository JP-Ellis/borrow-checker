<script lang="ts">
import { call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import DiscardStates from './DiscardStates.svelte';
import { afterPreviewDiscard, type DiscardState, isDiscarding, readyCounts } from './discard.ts';
import type { Discards } from './discards.svelte.ts';

/** Previews the discard of `batch`, then offers to confirm it. */
const { batch, discards }: { batch: string; discards: Discards } = $props();

const writes = useWriteEpoch();
// A write can change what the discard would do, or block it.
const preview = resource(
  () => ({ batch, writes: writes.value }),
  async (key) => (await call('preview_discard', { batch: key.batch })).value,
);

const current = $derived.by((): DiscardState => {
  if (discards.failure?.batch === batch) {
    return { kind: 'error', message: discards.failure.message };
  }
  const outcome = preview.error ?? preview.value;
  // While it reloads, `value` answers an earlier state of the ledger.
  return preview.busy || outcome === undefined ? { kind: 'loading' } : afterPreviewDiscard(outcome);
});

async function confirm() {
  const counts = readyCounts(current);
  if (counts === null) return;
  const { blocked } = await discards.confirm(batch, counts);
  if (blocked) preview.refetch();
}
</script>

<DiscardStates
  {current}
  confirming={isDiscarding(discards.inFlight, batch)}
  onconfirm={confirm}
  onclose={() => discards.disarm()}
/>
