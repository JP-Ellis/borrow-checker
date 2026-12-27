<script lang="ts">
import type { BackupInfo, BackupSettings } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import SkeletonBar from '#lib/components/SkeletonBar.svelte';
import type { Resource } from '#lib/resource.svelte.ts';
import BackupFields from './BackupFields.svelte';
import BackupRow from './BackupRow.svelte';
import { isHighlighted, isMissing } from './backup.ts';
import type { BackupPool } from './backup-pool.svelte.ts';
import type { BackupSettingsDraft } from './backup-settings.svelte.ts';
import SaveBar from './SaveBar.svelte';

interface Props {
  settings: Pick<Resource<unknown, BackupSettings>, 'error'>;
  /** The staged edits of `settings`. */
  draft: BackupSettingsDraft;
  backups: Pick<Resource<unknown, BackupInfo[]>, 'error'>;
  /** The backups that `backups` loaded. */
  pool: BackupPool;
  /** The path of the backup to highlight. */
  wanted: string | null;
}

/** The backup settings, and the open ledger's backups. */
const { settings, draft, backups, pool, wanted }: Props = $props();

const SKELETON_ROWS = [0, 1, 2];
</script>

<SaveBar
  name="backup"
  open={draft.dirty}
  saving={draft.saving}
  blocked={!draft.valid}
  onsave={() => draft.save()}
  ondiscard={() => draft.discard()}
/>

<div class="panel">
  <h1>Backup</h1>
  <p class="intro">
    Automatic pre-migration snapshots and manual backups. Changes are staged until you save.
  </p>

  {#if draft.error !== undefined}
    <div class="banner"><ErrorBanner message={draft.error} /></div>
  {/if}
  {#if settings.error}
    <ErrorBanner message={`Error loading the backup settings: ${settings.error.message}`} />
  {:else if draft.text === undefined}
    <div class="loading" role="status" aria-label="backup settings loading">
      {#each SKELETON_ROWS as row (row)}
        <SkeletonBar width="24rem" />
      {/each}
    </div>
  {:else}
    <BackupFields
      text={draft.text}
      disabled={draft.saving}
      onedit={(fields) => draft.edit(fields)}
    />
  {/if}

  <button
    type="button"
    data-testid="backup-create"
    disabled={pool.busy}
    onclick={() => pool.create()}
  >
    Create backup now
  </button>

  <h2>Existing backups</h2>
  {#if pool.message?.kind === 'error'}
    <ErrorBanner message={pool.message.text} />
  {:else if pool.message !== null}
    <p class="status" role="status">{pool.message.text}</p>
  {/if}
  {#if backups.error}
    <ErrorBanner message={`Error loading the backups: ${backups.error.message}`} />
  {/if}
  {#if pool.backups !== undefined}
    {#if isMissing(wanted, pool.backups)}
      <p class="missing" role="status" data-testid="backup-missing">
        That snapshot is no longer in the backup pool; retention or a delete removed it.
      </p>
    {/if}
    {#if pool.backups.length === 0}
      <p class="empty">No backups yet.</p>
    {/if}
    <ul data-testid="backup-list">
      {#each pool.backups as backup (backup.file_name)}
        <BackupRow {backup} {pool} highlighted={isHighlighted(backup, wanted)} />
      {/each}
    </ul>
  {:else if !backups.error}
    <div class="loading" role="status" aria-label="backups loading">
      {#each SKELETON_ROWS as row (row)}
        <SkeletonBar width="24rem" />
      {/each}
    </div>
  {/if}
</div>

<style lang="scss">
@use 'settings';

.panel { @include settings.panel; }
h1 { @include settings.title; }
.intro { @include settings.intro; }
.banner { margin-block-end: var(--bc-space-4); }

h2 {
  @include settings.title;
  margin-top: var(--bc-space-7);
}

button { @include settings.add-button; }

.loading {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-3);
  overflow: hidden;
}

.status {
  margin: 0;
  padding: var(--bc-space-3) var(--bc-space-4);
  background: var(--bc-accent-soft);
  color: var(--bc-ink);
  border-radius: var(--bc-radius-card);
}

.missing {
  color: var(--bc-warn);
  font-size: var(--bc-text-caption);
  margin: var(--bc-space-2) 0 0;
}

.empty {
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
  margin: 0;
}

ul {
  list-style: none;
  margin: var(--bc-space-2) 0 0;
  padding: 0;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
}
</style>
