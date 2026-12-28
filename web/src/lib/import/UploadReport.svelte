<script lang="ts">
import StatusPill from '#lib/components/StatusPill.svelte';
import { FILE_STATUSES, type FileUpload, statusDetail, uploadLine } from './upload.ts';

/** How an upload is going, then what became of each file. */
const { files }: { files: readonly FileUpload[] } = $props();
</script>

<div class="report" data-testid="import-uploads">
  <p class="summary" role="status">{uploadLine(files)}</p>
  <ul aria-label="uploaded files">
    <!-- Two files from different directories can share a name. -->
    {#each files as { name, status }, i (i)}
      {const detail = $derived(statusDetail(status))}
      <li>
        <StatusPill {...FILE_STATUSES[status.kind]} />
        <code>{name}</code>
        {#if detail !== null}
          <span class={['detail', status.kind]}>{detail}</span>
        {/if}
      </li>
    {/each}
  </ul>
</div>

<style lang="scss">
@use 'import';

.report {
  @include import.panel;
  margin-block-end: var(--bc-space-4);

  &:last-child { margin-block-end: 0; }
}

.summary {
  @include import.summary;
  overflow-wrap: anywhere;
}

ul {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-2);
  list-style: none;
  margin: 0;
  padding: 0;
}

li {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-1) var(--bc-space-3);
}

code {
  font-family: var(--bc-font-mono);
  overflow-wrap: anywhere;
}

.detail {
  flex-basis: 100%;
  font-size: var(--bc-text-caption);
  overflow-wrap: anywhere;
}

.refused { color: var(--bc-bad); }
.unanswered { color: var(--bc-warn); }
</style>
