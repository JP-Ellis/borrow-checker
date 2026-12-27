<script lang="ts">
import type { TransactionProvenance } from '#lib/api/generated/contract.ts';
import { deleteHeadline, deleteWarnings, type Lookup, mayBeImported } from './actions.ts';

interface Props {
  /** Where the transaction was imported from. */
  provenance: Lookup<TransactionProvenance>;
  /** Whether the stored transaction is reconciled. */
  reconciled: boolean;
  /** Whether the form holds unsaved edits. */
  dirty: boolean;
  /** Whether a delete or a save is under way. */
  busy: boolean;
  /** `forget` lets a later import create the transaction again. */
  onconfirm: (forget: boolean) => void;
  oncancel: () => void;
}

/** Asks before a transaction is deleted, and what a later import of it should do. */
const { provenance, reconciled, dirty, busy, onconfirm, oncancel }: Props = $props();

let primary: HTMLButtonElement;
// A disabled button takes no focus, so it waits for the answer.
$effect(() => {
  if (provenance !== undefined) primary.focus();
});
</script>

<span role="status">{deleteHeadline(provenance)}</span>
{#each deleteWarnings(reconciled, dirty) as warning (warning)}
  <span class="warning">{warning}</span>
{/each}
<button
  bind:this={primary}
  type="button"
  disabled={busy || provenance === undefined}
  onclick={() => onconfirm(false)}
>
  {mayBeImported(provenance) ? 'Delete, skip on re-import' : 'Delete'}
</button>
{#if mayBeImported(provenance)}
  <button type="button" disabled={busy} onclick={() => onconfirm(true)}>
    Delete, allow re-import
  </button>
{/if}
<button type="button" onclick={oncancel}>Cancel</button>

<style lang="scss">
@use 'panel';

.warning { color: var(--bc-warn); }
button { @include panel.button; }
</style>
