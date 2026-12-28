<script lang="ts">
import type { RunState } from '#lib/import/model.ts';
import RunPanel from '#lib/import/RunPanel.svelte';
import UploadButton from '#lib/import/UploadButton.svelte';
import type { FileStatus } from '#lib/import/upload.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { preview } from '#lib/testing/import.ts';
import { importRun } from '#lib/testing/import-run.ts';
import Specimen from '../../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });
provideToasts(new ToastStore());

const STORED: FileStatus = { kind: 'stored' };
const TAKEN: FileStatus = {
  kind: 'refused',
  reason: "conflict: a different file named '2026-04.csv' is already there",
};
const UNREAD: FileStatus = {
  kind: 'refused',
  reason:
    "validation error: the profile would not import 'everyday-account-transactions-2026-05.ofx': it reads only names that match '*.csv'",
};

const STATES: [caption: string, state: RunState, files: [name: string, status: FileStatus][]][] = [
  [
    'uploading',
    { kind: 'uploading' },
    [
      ['2026-03.csv', STORED],
      ['2026-04.csv', { kind: 'sending' }],
      ['2026-05.csv', { kind: 'waiting' }],
    ],
  ],
  [
    'some stored, with the preview that follows',
    { kind: 'previewed', preview: preview(), changed: false },
    [
      ['2026-03.csv', STORED],
      ['2026-02.csv', { kind: 'present' }],
      ['2026-04.csv', TAKEN],
      ['everyday-account-transactions-2026-05.ofx', UNREAD],
    ],
  ],
  ['none stored', { kind: 'idle' }, [['2026-04.csv', TAKEN]]],
  [
    'no answer',
    { kind: 'idle' },
    [
      [
        '2026-03.csv',
        {
          kind: 'unanswered',
          reason: 'internal error: network error: TypeError: Failed to fetch',
        },
      ],
    ],
  ],
];

const runs = STATES.map(([caption, state, files]) => {
  const run = importRun();
  run.state = state;
  run.uploads = files.map(([name, status]) => ({ name, status }));
  return { caption, run };
});
</script>

<div class="page">
  <Specimen caption="ready"
    ><UploadButton profile="everyday" disabled={false} onchoose={() => {}} /></Specimen
  >
  <Specimen caption="disabled"
    ><UploadButton profile="card" disabled onchoose={() => {}} /></Specimen
  >
  {#each runs as { caption, run } (caption)}
    <Specimen {caption}><RunPanel {run} /></Specimen>
  {/each}
</div>

<style lang="scss">
div {
  display: flex;
  flex-direction: column;
  gap: 32px;
}
</style>
