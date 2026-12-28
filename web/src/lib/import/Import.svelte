<script lang="ts">
import { onDestroy, untrack } from 'svelte';
import type { ImportBatchInfo, ImportProfiles } from '#lib/api/generated/contract.ts';
import type { Resource } from '#lib/resource.svelte.ts';
import { useCatalog } from '#lib/stores/catalog.svelte.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { useMetaKeys } from '#lib/stores/meta-keys.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import History from './History.svelte';
import { autoStartTarget, releaseErrorText } from './model.ts';
import Profiles from './Profiles.svelte';
import { ImportRun } from './run.svelte.ts';
import { closedPageToast, UPLOAD_NOT_STARTED } from './upload.ts';

interface Props {
  profiles: Pick<Resource<unknown, ImportProfiles>, 'value' | 'error'>;
  batches: Pick<Resource<unknown, ImportBatchInfo[]>, 'value' | 'error'>;
  /** The profile to preview once the list loads. */
  wanted: string | null;
  /** The batch to highlight in History. */
  batch: string | null;
  /** Whether that batch's discard opens too. */
  armDiscard: boolean;
}

/** Runs an import profile with a preview of every row, and lists past runs. */
const { profiles, batches, wanted, batch, armDiscard }: Props = $props();

const catalog = useCatalog();
const currencies = useCurrencies();
const metaKeys = useMetaKeys();
const writes = useWriteEpoch();
const toasts = useToasts();

/** A run can create accounts, tags, payees, currencies and metadata keys. */
function refreshShared() {
  catalog.refresh();
  currencies.refresh();
  metaKeys.refresh();
  writes.bump();
}

const run = new ImportRun({
  written: refreshShared,
  releaseFailed: (error) => toasts.push('error', releaseErrorText(error)),
  uploadNotStarted: () => toasts.push('error', UPLOAD_NOT_STARTED),
  uploadedAfterLeaving: (profile, files) => {
    const { kind, message } = closedPageToast(profile, files);
    // Nothing else reports a file that was not stored.
    if (kind === 'error') toasts.pushSticky(kind, message);
    else toasts.push(kind, message);
  },
});
onDestroy(() => run.leave());

/** Each `wanted` starts once, so a preview the user closes stays closed. */
let started: string | null = null;
$effect(() => {
  if (profiles.value === undefined) return;
  const target = autoStartTarget(wanted, profiles.value);
  if (target === null || target === started) return;
  started = target;
  untrack(() => void run.preview(target));
});
</script>

<div class="page import">
  <h1>Import</h1>
  <section aria-labelledby="import-profiles-title">
    <h2 id="import-profiles-title">Profiles</h2>
    <Profiles {profiles} {run} />
  </section>
  <section aria-labelledby="import-history-title">
    <h2 id="import-history-title">History</h2>
    <History {batches} highlighted={batch} {armDiscard} onwritten={refreshShared} />
  </section>
</div>

<style lang="scss">
.import { max-width: 1100px; }

h1 {
  font-family: var(--bc-font-sans);
  font-size: var(--bc-text-page-title);
  color: var(--bc-ink);
  margin-block-end: var(--bc-space-5);
}

section { margin-block-end: var(--bc-space-7); }

h2 {
  font-family: var(--bc-font-sans);
  font-size: var(--bc-text-section);
  color: var(--bc-ink);
  margin-block-end: var(--bc-space-3);
}
</style>
