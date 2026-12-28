<script lang="ts">
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import Failure from './Failure.svelte';
import Outcome from './Outcome.svelte';
import Preview from './Preview.svelte';
import type { ImportRun } from './run.svelte.ts';
import UploadReport from './UploadReport.svelte';

/** The open profile's run, in whatever state it is. */
const { run }: { run: ImportRun } = $props();

const current = $derived(run.state);
</script>

{#if run.uploads.length > 0}
  <UploadReport files={run.uploads} />
{/if}
{#if current.kind === 'previewing'}
  <p role="status" aria-live="polite">Parsing the source…</p>
{:else if 'preview' in current}
  <!-- A commit or release keeps its preview on screen, and a new preview starts at its first page. -->
  {#key current.preview}
    <Preview
      preview={current.preview}
      changed={current.kind === 'previewed' && current.changed}
      {run}
    />
  {/key}
{:else if current.kind === 'done'}
  <Outcome result={current.result} warnings={current.warnings} ondismiss={() => run.dismiss()} />
{:else if current.kind === 'failed'}
  <Failure failure={current.failure} />
{:else if current.kind === 'error'}
  <ErrorBanner message={current.message} />
{/if}

<style lang="scss">
p { color: var(--bc-ink-mute); }
</style>
