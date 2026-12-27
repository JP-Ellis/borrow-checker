<script lang="ts">
import { type AccountRef, call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import LifecyclePanel from './LifecyclePanel.svelte';
import { previewOf } from './preview.ts';
import type { LifecycleWrite } from './write.svelte.ts';

interface Props {
  account: AccountRef;
  write: LifecycleWrite;
  ondone: () => void;
}

/** Archives `account`. */
const { account, write, ondone }: Props = $props();

const writes = useWriteEpoch();
const loaded = resource(
  () => ({ args: { id: account.id }, writes: writes.value }),
  async ({ args }) => (await call('preview_archive_account', args)).value,
);

function confirm(cascade: boolean) {
  const args = { id: account.id, cascade };
  void write.run(`archive ${account.name}`, () => call('archive_account', args), ondone);
}
</script>

<LifecyclePanel action="archive" preview={previewOf(loaded)} {write} onconfirm={confirm}>
  {#snippet warnings()}
    {#if loaded.value?.no_close_date}
      <p>this account has no close date</p>
    {/if}
  {/snippet}
</LifecyclePanel>

<style lang="scss">
p { color: var(--bc-warn); }
</style>
