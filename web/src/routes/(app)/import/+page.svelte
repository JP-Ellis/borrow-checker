<script lang="ts">
import { on } from 'svelte/events';
import { call } from '#lib/api/generated/contract.ts';
import { armRequested } from '#lib/import/history.ts';
import Import from '#lib/import/Import.svelte';
import { resource } from '#lib/resource.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import { page } from '$app/state';

// Loaded once: a reload that failed would replace the open run with an error.
const profiles = resource(
  () => 'list_import_profiles' as const,
  async (command) => (await call(command)).value,
);

const writes = useWriteEpoch();
const batches = resource(
  () => ({ writes: writes.value }),
  async () => (await call('list_import_batches')).value,
);
// Another window, or the CLI, may have run an import.
$effect(() => on(window, 'focus', () => batches.refetch()));

const query = $derived(page.url.searchParams);
</script>

<Import
  {profiles}
  {batches}
  wanted={query.get('profile')}
  batch={query.get('batch')}
  armDiscard={armRequested(query.get('discard'))}
/>
