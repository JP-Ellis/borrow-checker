<script lang="ts">
import type { ImportProfiles } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import SkeletonBar from '#lib/components/SkeletonBar.svelte';
import type { Resource } from '#lib/resource.svelte.ts';
import { blockReason, isBusy } from './model.ts';
import RunPanel from './RunPanel.svelte';
import type { ImportRun } from './run.svelte.ts';
import UploadButton from './UploadButton.svelte';

interface Props {
  profiles: Pick<Resource<unknown, ImportProfiles>, 'value' | 'error'>;
  run: ImportRun;
}

/** One row per profile, which opens on its run. */
const { profiles, run }: Props = $props();

const SKELETON_ROWS = [0, 1];
const SKELETON_WIDTHS = ['8rem', '3rem', '5rem'];
</script>

{#if profiles.error}
  <ErrorBanner message={`Failed to load import profiles: ${profiles.error.message}`} />
{:else if profiles.value === undefined}
  <table aria-label="import profiles loading">
    <tbody>
      {#each SKELETON_ROWS as row (row)}
        <tr class="row">
          {#each SKELETON_WIDTHS as width (width)}
            <td><SkeletonBar {width} /></td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
{:else}
  {const rootSet = $derived(profiles.value.documents_root_set)}
  {#if !rootSet}
    <p class="banner" role="alert" data-testid="import-root-banner">
      import.documents-root is not set. Importers read their statements from that directory: set it
      in the config file and restart, then every profile can preview.
    </p>
  {/if}
  {#if profiles.value.profiles.length === 0}
    <p class="empty">
      No import profiles. Create one with <code>borrow-checker profile create</code>, then reload
      this page.
    </p>
  {:else}
    <table aria-label="import profiles">
      <thead>
        <tr>
          <th>Name</th>
          <th>Importer</th>
          <th>Action</th>
        </tr>
      </thead>
      {#each profiles.value.profiles as profile (profile.name)}
        {const reason = $derived(blockReason(profile, rootSet))}
        <tbody data-testid={`import-profile-row-${profile.name}`}>
          <tr class="row">
            <td><span class="name">{profile.name}</span></td>
            <td><code>{profile.importer}</code></td>
            <td>
              <div class="actions">
                <button
                  type="button"
                  disabled={reason !== null || isBusy(run.state)}
                  onclick={() => run.preview(profile.name)}
                >
                  Preview
                </button>
                {#if reason === null}
                  <UploadButton
                    profile={profile.name}
                    disabled={isBusy(run.state)}
                    onchoose={(files) => void run.upload(profile.name, files)}
                  />
                {:else}
                  <span class="reason">{reason}</span>
                {/if}
              </div>
            </td>
          </tr>
          <tr>
            <td colspan="3">
              <details>
                <summary>config</summary>
                <pre>{profile.config_text}</pre>
              </details>
            </td>
          </tr>
          {#if run.active === profile.name}
            <tr>
              <td class="panel" colspan="3"><RunPanel {run} /></td>
            </tr>
          {/if}
        </tbody>
      {/each}
    </table>
  {/if}
{/if}

<style lang="scss">
@use 'import';

.banner {
  border-left: 3px solid var(--bc-warn);
  background: var(--bc-warn-soft);
  color: var(--bc-warn);
  padding: var(--bc-space-3) var(--bc-space-4);
  border-radius: var(--bc-radius-card);
  margin: 0 0 var(--bc-space-4);
}

.empty { @include import.empty; }
table { @include import.table; }
th { @include import.header-cell; }
.row { border-block-start: 1px solid var(--bc-border); }
td { @include import.cell; }
td.panel { @include import.panel-cell; }
button { @include import.button; }

.actions {
  @include import.actions;
  flex-wrap: wrap;
  gap: var(--bc-space-2);
}
code { font-family: var(--bc-font-mono); }

.name {
  font-family: var(--bc-font-sans);
  font-weight: 500;
}

.reason {
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
}

details,
pre {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  background: var(--bc-surface-alt);
  padding: var(--bc-space-3);
  border-radius: var(--bc-radius-card);
  margin: var(--bc-space-2) 0 0;
}

pre { white-space: pre-wrap; }

summary {
  cursor: pointer;
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
}
</style>
