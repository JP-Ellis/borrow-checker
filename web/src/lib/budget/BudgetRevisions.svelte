<script lang="ts">
import { tick } from 'svelte';
import {
  type BudgetRevisionView,
  type BudgetTreeNode,
  call,
  type TagInfo,
} from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import { today } from '#lib/period.ts';
import type { Loaded } from '#lib/requests.svelte.ts';
import { useNewTransaction } from '#lib/stores/new-transaction.svelte.ts';
import RevisionCard from './RevisionCard.svelte';
import RevisionForm from './RevisionForm.svelte';
import { addSeed, isStale } from './revision-draft.ts';
import { removalEffect } from './text.ts';
import type { BudgetWrite, WritePlace } from './write.svelte.ts';

interface Props {
  budget: Pick<BudgetTreeNode, 'id' | 'account_id' | 'label' | 'default_intent'>;
  revisions: Loaded<BudgetRevisionView[]>;
  /** Every tag; empty until they load. */
  tags: readonly TagInfo[];
  write: BudgetWrite;
  onarchived: () => void;
}

/** A budget's revisions, the form that adds or amends one, and its actions. */
const { budget, revisions, tags, write, onarchived }: Props = $props();

const newTransaction = useNewTransaction();
const busy = $derived(write.running !== null);

type Editor =
  | { revision: BudgetRevisionView; seed: null }
  | { revision: null; seed: BudgetRevisionView | null };
let editor = $state.raw<Editor | null>(null);
const editing = $derived(editor?.revision?.id);
let confirming = $state(false);

const id = $props.id();
let list = $state<HTMLElement>();
/** The revision whose removal waits for an answer, and the button that asked. */
let removing = $state.raw<{ id: string; opener: HTMLElement } | null>(null);

function amend(revision: BudgetRevisionView) {
  // A press on the one that is open must keep what was typed.
  if (busy || editing === revision.id) return;
  write.clear();
  editor = { revision, seed: null };
}

function add() {
  write.clear();
  editor = { revision: null, seed: addSeed(revisions.value ?? [], today()) };
}

function keep() {
  if (write.running === 'remove') return;
  removing?.opener.focus();
  removing = null;
}

async function remove({ id, effective_from }: BudgetRevisionView, button: HTMLElement) {
  const args = { budget_id: budget.id, revision_id: id };
  await write.run(
    'remove',
    `remove the revision from ${effective_from}`,
    () => call('remove_budget_revision', args),
    () => {
      removing = null;
      if (editing === id) editor = null;
    },
  );
  await tick();
  // The button lost the focus when the write disabled it.
  if (document.activeElement === document.body) (removing === null ? list : button)?.focus();
}

function archive() {
  const args = { budget_id: budget.id };
  void write.run('archive', 'archive the budget', () => call('archive_budget', args), onarchived);
}
</script>

{#snippet failed(place: WritePlace)}
  {const text = $derived(write.errorAt(place))}
  {#if text !== undefined}
    <p role="alert">{text}</p>
  {/if}
{/snippet}

<div class="column">
  <div class="heading">Revisions</div>
  {#if revisions.error}
    <ErrorBanner
      message={`Error loading revisions: ${revisions.error.message}${
        revisions.value === undefined ? '' : '. The list below is from before it.'
      }`}
    />
  {/if}
  {#if revisions.value !== undefined}
    {const removable = $derived(revisions.value.length > 1)}
    <section
      bind:this={list}
      class="list"
      aria-label="revisions"
      aria-busy={revisions.busy}
      tabindex="-1"
    >
      {#each revisions.value as revision, i (revision.id)}
        <RevisionCard
          {revision}
          selected={editing === revision.id}
          onselect={() => amend(revision)}
          onremove={removable ? (opener) => (removing = { id: revision.id, opener }) : undefined}
          disabled={busy}
        />
        {#if removable && removing?.id === revision.id}
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <fieldset
            class="confirm"
            aria-labelledby={`${id}-question`}
            onkeydown={(event) => event.key === 'Escape' && keep()}
          >
            <span id={`${id}-question`}>
              Remove the revision from {revision.effective_from}?
              {removalEffect(revisions.value, i)}
            </span>
            <button
              type="button"
              class="yes"
              disabled={busy}
              onclick={(event) => remove(revision, event.currentTarget)}
            >
              {write.running === 'remove' ? 'Removing…' : 'Yes, remove'}
            </button>
            <button
              type="button"
              disabled={write.running === 'remove'}
              onclick={keep}
              {@attach (cancel) => cancel.focus()}
            >
              Cancel
            </button>
          </fieldset>
        {/if}
      {/each}
    </section>
  {:else if !revisions.error}
    <div class="notice">Loading revisions…</div>
  {/if}
  {@render failed('remove')}

  {#if editor === null}
    <button
      type="button"
      class="add"
      disabled={busy || revisions.value === undefined}
      onclick={add}
    >
      ＋ add revision
    </button>
  {:else}
    {#key editor}
      <RevisionForm
        budgetId={budget.id}
        {...editor}
        defaultIntent={budget.default_intent}
        {tags}
        stale={editor.revision !== null &&
          revisions.value !== undefined &&
          isStale(editor.revision, revisions.value)}
        {write}
        onclose={() => {
          write.clear();
          editor = null;
        }}
      />
    {/key}
  {/if}

  <hr>
  <div class="heading">Actions</div>
  <div class="actions">
    <button
      type="button"
      data-testid="budget-new-transaction"
      onclick={() => newTransaction.open({ id: budget.account_id, name: budget.label })}
    >
      ＋ New transaction
    </button>
    {#if confirming}
      <div class="confirm">
        <span>Archive this budget?</span>
        <button type="button" class="yes" disabled={busy} onclick={archive}>
          {write.running === 'archive' ? 'Archiving…' : 'Yes, archive'}
        </button>
        <button
          type="button"
          disabled={write.running === 'archive'}
          onclick={() => (confirming = false)}
        >
          Cancel
        </button>
      </div>
    {:else}
      <button type="button" class="danger" onclick={() => (confirming = true)}>
        ⊘ Archive budget
      </button>
    {/if}
    {@render failed('archive')}
  </div>
</div>

<style lang="scss">
@use 'tokens/breakpoints' as bp;
@use 'mixins/focus';
@use 'form';

.column {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
  min-width: 0;
  padding: var(--bc-space-3);
  border-right: 1px solid var(--bc-border);

  @media (max-width: #{bp.$bp-md - 1px}) {
    border-right: 0;
    border-bottom: 1px solid var(--bc-border);
  }
}

.heading { @include form.heading; }

.list {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
  margin-bottom: var(--bc-space-2);

  &:focus-visible { @include focus.focus-ring(1px); }
}

.notice {
  padding: var(--bc-space-2);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
}

hr {
  width: 100%;
  margin: var(--bc-space-2) 0;
  border: 0;
  border-top: 1px solid var(--bc-border);
}

p {
  margin: 0;
  color: var(--bc-bad);
  font-size: var(--bc-text-caption);
}

.actions {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
}

button {
  @include form.button;
  padding-inline: var(--bc-space-2);
  text-align: left;

  &:hover:not(:disabled) { background: var(--bc-surface-alt); }
}

.add {
  border: 1px dashed var(--bc-border-strong);
  border-radius: var(--bc-radius-card);
  padding: var(--bc-space-2);
  color: var(--bc-ink-soft);
  text-align: center;
}

.danger {
  border-color: transparent;
  color: var(--bc-bad);
}

.confirm {
  margin: 0;
  border: 0;
  padding: 0;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-2);
  color: var(--bc-bad);
  font-size: var(--bc-text-caption);
}

.yes,
.yes:hover:not(:disabled) {
  border-color: var(--bc-bad);
  background: var(--bc-bad);
  color: var(--bc-bg);
}
</style>
