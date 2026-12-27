<script lang="ts">
import type { IsoDate } from '#lib/api/generated/contract.ts';
import { type Lookup, reverseHeadline, reverseWarnings } from './actions.ts';

interface Props {
  /** The stored transaction's date, which the reversal takes. */
  date: IsoDate;
  /** Whether the transaction already has a reversal. */
  reversed: Lookup<boolean>;
  /** Whether the form holds unsaved edits. */
  dirty: boolean;
  /** Whether a reversal or a save is under way. */
  busy: boolean;
  onconfirm: () => void;
  oncancel: () => void;
}

/** Asks before a reversing transaction is added. */
const { date, reversed, dirty, busy, onconfirm, oncancel }: Props = $props();

let primary: HTMLButtonElement;
// A disabled button takes no focus, so it waits for the answer.
$effect(() => {
  if (reversed !== undefined) primary.focus();
});
</script>

<span role="status">{reverseHeadline(date, reversed)}</span>
{#each reverseWarnings(reversed, dirty) as warning (warning)}
  <span class="warning">{warning}</span>
{/each}
<button
  bind:this={primary}
  type="button"
  disabled={busy || reversed === undefined}
  onclick={onconfirm}
>
  Reverse
</button>
<button type="button" onclick={oncancel}>Cancel</button>

<style lang="scss">
@use 'panel';

.warning { color: var(--bc-warn); }
button { @include panel.button; }
</style>
