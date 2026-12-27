<script lang="ts">
import { ApiError, type BackupInfo } from '#lib/api/generated/contract.ts';
import Backup from '#lib/settings/Backup.svelte';
import { BackupPool } from '#lib/settings/backup-pool.svelte.ts';
import { BackupSettingsDraft } from '#lib/settings/backup-settings.svelte.ts';
import { BACKUP_SETTINGS, backup } from '#lib/testing/backup.ts';
import Specimen from '../../../Specimen.svelte';

const LIST = [
  backup('pre-discard', '20260703-091500000', 512),
  backup('pre-migration', '20260701-020000000', 1_258_291),
];
const FAILURE = new ApiError({ kind: 'internal', detail: 'the directory is not readable' });

const pool = (list: BackupInfo[] | undefined) =>
  new BackupPool(() => list, { changed: () => {}, failed: () => {}, reload: () => {} });
const draft = (loaded: boolean) =>
  new BackupSettingsDraft(
    () => (loaded ? BACKUP_SETTINGS : undefined),
    () => {},
  );

const listed = pool(LIST);
const clean = draft(true);
const edited = draft(true);
edited.edit({ dir: '/mnt/backups', retainDays: '1.5' });
</script>

<div class="page">
  <Specimen caption="loading">{@render section(draft(false), pool(undefined), null)}</Specimen>
  <Specimen caption="failed">
    {@render section(draft(false), pool(undefined), null, FAILURE)}
  </Specimen>
  <Specimen caption="clean, one backup highlighted">
    {@render section(clean, listed, LIST[1]?.path ?? null)}
  </Specimen>
  <Specimen caption="edited, with a limit that does not parse and a linked backup that is gone">
    {@render section(edited, listed, '20260601-020000000.pre-discard.sqlite')}
  </Specimen>
  <Specimen caption="no backups">{@render section(clean, pool([]), null)}</Specimen>
</div>

{#snippet section(
  fields: BackupSettingsDraft,
  backups: BackupPool,
  wanted: string | null,
  cause?: ApiError,
)}
  <Backup
    settings={{ error: cause }}
    draft={fields}
    backups={{ error: cause }}
    pool={backups}
    {wanted}
  />
{/snippet}
