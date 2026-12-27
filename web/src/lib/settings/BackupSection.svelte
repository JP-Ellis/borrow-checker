<script lang="ts">
import { onDestroy } from 'svelte';
import { call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import Backup from './Backup.svelte';
import { BackupPool } from './backup-pool.svelte.ts';
import { BackupSettingsDraft } from './backup-settings.svelte.ts';

/** Loads the backup settings and the open ledger's backups. */
const { wanted }: { wanted: string | null } = $props();

const toasts = useToasts();

const settings = resource(
  () => 'get_backup_settings' as const,
  async (command) => (await call(command)).value,
);
const backups = resource(
  () => 'list_backups' as const,
  async (command) => (await call(command)).value,
);

let mounted = true;
onDestroy(() => {
  mounted = false;
});

/** The section shows its own failures while it is open. */
function failed(message: string) {
  if (!mounted) toasts.pushSticky('error', message);
}

const draft = new BackupSettingsDraft(() => settings.value, failed);
const pool = new BackupPool(() => backups.value, {
  changed: () => backups.refetch(),
  failed,
  // The restored ledger replaces everything on screen, on any page.
  reload: () => location.reload(),
});
</script>

<Backup {settings} {draft} {backups} {pool} {wanted} />
