<script module lang="ts">
/** The confirmation that is open. */
export type Gate = 'delete' | 'reverse' | null;
</script>

<script lang="ts">
import { type ApiError, call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { alreadyReversed, deletedText, type Lookup } from './actions.ts';
import DeleteGate from './DeleteGate.svelte';
import type { StoredEditor } from './editor.svelte.ts';
import ReverseGate from './ReverseGate.svelte';

/** Deletes or reverses the stored transaction, each after a confirmation. */
let { editor, gate = $bindable() }: { editor: StoredEditor; gate: Gate } = $props();

const id = $derived(editor.stored.id);
const busy = $derived(editor.saving || editor.acting);

const provenance = resource(
  () => (gate === 'delete' ? { id } : undefined),
  async (key) => (await call('transaction_provenance', key)).value,
);
const reversed = resource(
  () => (gate === 'reverse' ? { id } : undefined),
  async (key) => alreadyReversed((await call('get_transaction_audit', key)).value),
);

function lookup<T>({
  value,
  error,
}: {
  value: T | undefined;
  error: ApiError | undefined;
}): Lookup<T> {
  return error === undefined ? value : 'failed';
}

let element: HTMLElement;
// Focus returns to the button that opened a confirmation, so the panel keeps its keys.
let opener: Gate = null;
$effect(() => {
  if (gate === null && opener !== null) {
    element.querySelector<HTMLElement>(`[data-opens='${opener}']`)?.focus();
  }
  opener = gate;
});

function close() {
  gate = null;
}

async function remove(forget: boolean) {
  const target = id;
  const done = await editor.act('delete', async () => {
    const outcome = await call('delete_transaction', { id: target, forget_provenance: forget });
    return deletedText(outcome.value, target);
  });
  if (done) close();
}

async function reverse() {
  const done = await editor.act('reverse', async () => {
    await call('reverse_transaction', { id });
    return 'Reversal added.';
  });
  if (done) close();
}
</script>

<div class="actions" bind:this={element}>
  {#if gate === 'delete'}
    <DeleteGate
      provenance={lookup(provenance)}
      reconciled={editor.stored.reconciliation === 'Reconciled'}
      dirty={editor.dirty}
      {busy}
      onconfirm={remove}
      oncancel={close}
    />
  {:else if gate === 'reverse'}
    <ReverseGate
      date={editor.stored.date}
      reversed={lookup(reversed)}
      dirty={editor.dirty}
      {busy}
      onconfirm={reverse}
      oncancel={close}
    />
  {:else}
    <!-- A reversal follows its original and cannot be reversed itself. -->
    {#if editor.stored.reverses === null}
      <button
        type="button"
        data-opens="reverse"
        disabled={busy}
        onclick={() => {
          gate = 'reverse';
        }}
      >
        Reverse
      </button>
    {/if}
    <button
      type="button"
      data-opens="delete"
      disabled={busy}
      onclick={() => {
        gate = 'delete';
      }}
    >
      Delete
    </button>
  {/if}
</div>

<style lang="scss">
@use 'panel';

.actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-2);
  padding-block-end: var(--bc-space-5);
}

button { @include panel.button; }
</style>
