<script lang="ts">
import { ApiError } from '#lib/api/generated/contract.ts';
import BatchRow from '#lib/import/BatchRow.svelte';
import { Discards } from '#lib/import/discards.svelte.ts';
import History from '#lib/import/History.svelte';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { batch, discardCounts } from '#lib/testing/import.ts';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import Specimen from '../../../Specimen.svelte';

provideToasts(new ToastStore());
provideWriteEpoch(new WriteEpoch());

const failure = new ApiError({ kind: 'internal', detail: 'database is locked' });
const counts = discardCounts({
  removed_postings: 4,
  removed_transactions: 4,
  edited_postings: 2,
});
const discarded = batch({
  id: 'batch-0003',
  state: { kind: 'discarded' },
  discard: {
    counts,
    discarded_at: '2026-10-10T02:00:00Z',
    snapshot: '/backups/ledger_x/20261010-020000000.pre-discard.sqlite',
  },
});
const BATCHES = [
  batch(),
  batch({ id: 'batch-0002', state: { kind: 'incomplete' }, counts: null, finished_at: null }),
  discarded,
  batch({ id: 'batch-0004', profile: null }),
];

const discards = new Discards({ written: () => {}, notify: () => {} });
discards.toggle(discarded.id);
discards.countsChanged = discarded.id;
</script>

<div class="page">
  <Specimen caption="loading">{@render history(undefined)}</Specimen>
  <Specimen caption="failed">{@render history(undefined, failure)}</Specimen>
  <Specimen caption="no batches">{@render history([])}</Specimen>
  <Specimen caption="every state, the first highlighted">{@render history(BATCHES)}</Specimen>
  <Specimen caption="a discarded batch with its details open">
    <div class="wide">
      <table>
        <BatchRow batch={discarded} highlighted={false} {discards} onhighlight={() => {}} />
      </table>
    </div>
  </Specimen>
</div>

{#snippet history(value: typeof BATCHES | undefined, cause?: ApiError)}
  <History
    batches={{ value, error: cause }}
    highlighted="batch-0001"
    armDiscard={false}
    onwritten={() => {}}
  />
{/snippet}

<style lang="scss">
.page {
  display: flex;
  flex-direction: column;
  gap: 32px;
}

.wide { overflow-x: auto; }
</style>
