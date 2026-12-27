<script lang="ts">
import { untrack } from 'svelte';
import type { AccountNode, Transaction } from '#lib/api/generated/contract.ts';
import AuditTrail from './AuditTrail.svelte';
import DetailActions, { type Gate } from './DetailActions.svelte';
import { type Saved, StoredEditor } from './editor.svelte.ts';
import { isTyping } from './keys.ts';
import ReversalNote from './ReversalNote.svelte';
import type { SaveWarning } from './save-text.ts';
import TransactionForm from './TransactionForm.svelte';

interface Props {
  /** The latest copy that the list has. */
  transaction: Transaction;
  /** Every account. */
  nodes: readonly AccountNode[];
  /** The postings the list's filter picks out, by id. */
  matched: readonly string[];
  /** Runs after each save, once the list has been told to reload. */
  onsaved?: ((saved: Saved) => void) | undefined;
  /** What the server said about a save made elsewhere. A new list replaces the band. */
  warnings?: readonly SaveWarning[] | undefined;
}

/**
 * The editor of one stored transaction. Outside its boxes, Escape closes the
 * open confirmation or else discards, Ctrl+S saves and `a` shows the audit
 * trail. Mount one per transaction.
 */
const { transaction, nodes, matched, onsaved, warnings = [] }: Props = $props();

const editor = untrack(() => new StoredEditor(transaction, (saved) => onsaved?.(saved)));
const reversed = $derived(editor.stored.reverses);
const warned = $derived(new Set(editor.warnings.map(({ account }) => account)));
let audit = $state(false);
let gate = $state<Gate>(null);

$effect(() => {
  const copy = transaction;
  // It waits for a save to settle, and is then looked at again.
  if (editor.saving) return;
  untrack(() => editor.offer(copy));
});

$effect(() => {
  if (warnings.length > 0) editor.warn(warnings);
});

function onkeydown(event: KeyboardEvent) {
  if (isTyping(event)) return;
  const command = event.ctrlKey || event.metaKey;
  if (event.key === 'Escape' && gate !== null) {
    gate = null;
    // The list would close the row on it.
    event.stopPropagation();
  } else if (event.key === 'Escape') {
    // The key goes on to the list, which closes the row.
    if (editor.stale) void editor.reload();
    else editor.discard();
    return;
  } else if (command && event.key.toLowerCase() === 's') void editor.save();
  else if (event.key === 'a' && !command && !event.altKey) audit = !audit;
  else return;
  event.preventDefault();
}
</script>

<!-- A click on its text focuses it, so the keys reach it. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="detail" aria-label="transaction details" tabindex="-1" {onkeydown}>
  {#if reversed !== null}
    <ReversalNote original={reversed} />
  {/if}
  <TransactionForm
    form={editor.form}
    {nodes}
    dirty={editor.dirty}
    locked={reversed === null ? null : editor.stored.postings}
    {matched}
    {warned}
  />
  {#if audit}
    <AuditTrail id={transaction.id} />
  {/if}
  <DetailActions {editor} bind:gate />
  {#if editor.warnings.length > 0}
    <div class="warnings" role="status" data-testid="tx-warnings">
      <!-- Two warnings can be equal, and a save replaces them all. -->
      {#each editor.warnings as { text }, i (i)}
        <div>{text}</div>
      {/each}
    </div>
  {/if}
  {#if editor.dirty || editor.stale}
    <div class="save">
      <p aria-live="polite" class={[editor.error !== undefined && 'failure']}>
        {editor.error ?? 'unsaved changes'}
      </p>
      {#if editor.stale}
        <button type="button" aria-label="discard and reload" onclick={() => editor.reload()}>
          Discard and reload
        </button>
      {:else}
        <button
          type="button"
          aria-label="discard changes"
          disabled={editor.saving}
          onclick={() => editor.discard()}
        >
          Discard
        </button>
        <button
          type="button"
          aria-label="save transaction"
          disabled={editor.form.blocked || editor.acting}
          onclick={() => editor.save()}
        >
          Save
        </button>
      {/if}
    </div>
  {/if}
</section>

<style lang="scss">
@use 'panel';

.detail {
  @include panel.panel;
  border-bottom: 1px solid var(--bc-border);
}

.warnings {
  @include panel.band;
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
  background: var(--bc-warn-soft);
  color: var(--bc-warn);
  font-size: var(--bc-text-caption);
}

.save { @include panel.save-bar; }

button { @include panel.button; }
</style>
