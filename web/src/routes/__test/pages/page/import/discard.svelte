<script lang="ts">
import DiscardStates from '#lib/import/DiscardStates.svelte';
import type { DiscardState } from '#lib/import/discard.ts';
import { discardCounts } from '#lib/testing/import.ts';
import Specimen from '../../../Specimen.svelte';

const counts = discardCounts({
  removed_postings: 120,
  removed_transactions: 42,
  edited_postings: 2,
  removed_tags: 2,
});

const STATES: [caption: string, current: DiscardState, confirming: boolean][] = [
  ['loading', { kind: 'loading' }, false],
  ['ready', { kind: 'ready', counts, snapshot_planned: true }, false],
  ['in flight, with no snapshot', { kind: 'ready', counts, snapshot_planned: false }, true],
  [
    'blocked',
    {
      kind: 'blocked',
      dependants: [
        {
          batch_id: 'batch-0002',
          importer: 'csv',
          started_at: '2026-10-11T09:30:00Z',
          postings: 3,
          transactions: 2,
          edited: 0,
        },
      ],
    },
    false,
  ],
  ['failed', { kind: 'error', message: 'internal error: disk full' }, false],
];
</script>

<div class="page">
  {#each STATES as [caption, current, confirming] (caption)}
    <Specimen {caption}>
      <DiscardStates {current} {confirming} onconfirm={() => {}} onclose={() => {}} />
    </Specimen>
  {/each}
</div>

<style lang="scss">
div {
  display: flex;
  flex-direction: column;
  gap: 32px;
}
</style>
