<script lang="ts">
import { type AccountRef, call, type IsoDate } from '#lib/api/generated/contract.ts';
import { isIsoDate, today } from '#lib/period.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import CloseWarnings from './CloseWarnings.svelte';
import LifecyclePanel from './LifecyclePanel.svelte';
import { previewOf } from './preview.ts';
import type { LifecycleWrite } from './write.svelte.ts';

interface Props {
  account: AccountRef;
  write: LifecycleWrite;
  ondone: () => void;
}

/** Closes `account` on a chosen date, today unless changed. */
const { account, write, ondone }: Props = $props();

const initial = today();
let on = $state<IsoDate | null>(initial);

const writes = useWriteEpoch();
const loaded = resource(
  () => (on === null ? undefined : { args: { id: account.id, on }, writes: writes.value }),
  async ({ args }) => (await call('preview_close_account', args)).value,
);

function confirm(cascade: boolean) {
  if (on === null) return;
  const args = { id: account.id, on, cascade };
  void write.run(`close ${account.name}`, () => call('close_account', args), ondone);
}
</script>

<LifecyclePanel
  action="close"
  preview={on === null ? { state: 'undated' } : previewOf(loaded)}
  {write}
  onconfirm={confirm}
>
  {#snippet field()}
    <label>
      close on
      <input
        type="date"
        value={initial}
        onchange={({ currentTarget: { value } }) => (on = isIsoDate(value) ? value : null)}
      >
    </label>
    {#if on === null}
      <p>enter a close date</p>
    {/if}
  {/snippet}
  {#snippet warnings()}
    {#if loaded.value && on !== null}
      <CloseWarnings preview={loaded.value} {on} />
    {/if}
  {/snippet}
</LifecyclePanel>

<style lang="scss">
@use 'mixins/focus';

label {
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);
}

input {
  font: inherit;
  color: var(--bc-ink);
  background: var(--bc-surface);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1) var(--bc-space-2);

  &:focus-visible { @include focus.focus-ring(2px); }
}

p { color: var(--bc-warn); }
</style>
