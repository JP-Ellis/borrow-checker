<script lang="ts">
import type { PluginInfo } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import SkeletonBar from '#lib/components/SkeletonBar.svelte';
import StatusPill from '#lib/components/StatusPill.svelte';
import type { Resource } from '#lib/resource.svelte.ts';

/** The installed plugins, or the state of loading them. */
const { plugins }: { plugins: Pick<Resource<unknown, PluginInfo[]>, 'value' | 'error'> } = $props();

const SKELETON_ROWS = [0, 1, 2];
const SKELETON_WIDTHS = ['8rem', '5rem', '2rem', '10rem', '4rem'];
</script>

<div class="page plugins">
  <h1>Plugins</h1>

  {#if plugins.error}
    <ErrorBanner message={`Error loading plugins: ${plugins.error.message}`} />
  {:else if plugins.value?.length === 0}
    <p class="empty">
      No plugins installed — drop <code>.wasm</code> files into your plugins directory to add
      importers and reports.
    </p>
  {:else}
    <div class="scroll">
      <table>
        <thead>
          <tr>
            <th>Name</th>
            <th>Kind</th>
            <th>ABI</th>
            <th>File</th>
            <th>Status</th>
          </tr>
        </thead>
        <tbody>
          {#if plugins.value === undefined}
            {#each SKELETON_ROWS as row (row)}
              <tr>
                {#each SKELETON_WIDTHS as width (width)}
                  <td><SkeletonBar {width} /></td>
                {/each}
              </tr>
            {/each}
          {:else}
            {#each plugins.value as { name, kind, sdk_abi, file_name, is_deprecated } (name)}
              <tr>
                <td class="name">{name}</td>
                <td>{kind}</td>
                <td><code class="abi">{sdk_abi}</code></td>
                <td><code class="file">{file_name}</code></td>
                <td>
                  {#if is_deprecated}
                    <StatusPill label="deprecated" tone="warn" />
                  {:else}
                    <StatusPill label="loaded" tone="good" />
                  {/if}
                </td>
              </tr>
            {/each}
          {/if}
        </tbody>
      </table>
    </div>
  {/if}
</div>

<style lang="scss">
@use 'tokens/breakpoints' as bp;

.plugins {
  padding: var(--bc-space-5);
  max-width: 900px;
}

h1 {
  font-size: var(--bc-text-page-title);
  color: var(--bc-ink);
  margin-block-end: var(--bc-space-5);
}

.empty {
  color: var(--bc-ink-soft);
  padding: var(--bc-space-5) 0;

  code {
    font-family: var(--bc-font-mono);
    color: var(--bc-ink);
  }
}

/* Keeps a long name from scrolling the whole page. */
.scroll { overflow-x: auto; }

table {
  width: 100%;
  border-collapse: collapse;
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-card);
  overflow: hidden;
}

th {
  text-align: start;
  padding: var(--bc-space-3) var(--bc-space-4);
  background: var(--bc-surface);
  color: var(--bc-ink-soft);
  font-size: var(--bc-text-caption);
  font-weight: 600;
  border-block-end: 1px solid var(--bc-border);
}

tbody tr {
  border-block-end: 1px solid var(--bc-border);

  &:last-child { border-block-end: none; }
  &:hover { background: var(--bc-surface-alt); }
}

td {
  padding: var(--bc-space-3) var(--bc-space-4);
  color: var(--bc-ink);
  vertical-align: middle;
}

.name { font-weight: 500; }

/* Fits all five columns on a phone. */
@media (max-width: #{bp.$bp-md - 1px}) {
  th,
  td { padding-inline: var(--bc-space-2); }
}

.abi,
.file {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
}

.abi { color: var(--bc-ink-soft); }
.file { color: var(--bc-ink-mute); }
</style>
