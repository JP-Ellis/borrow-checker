<script lang="ts">
import type { Snippet } from 'svelte';
import type { Amount, Period, TagInfo } from '#lib/api/generated/contract.ts';
import TagFilterSelect from '#lib/components/TagFilterSelect.svelte';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { previewTarget, readPeriod } from '#lib/wasm.ts';
import PeriodEditor from './PeriodEditor.svelte';
import type { RevisionDraft } from './revision-draft.ts';
import { INTENT_LABELS, moneyText, ROLLOVER_LABELS } from './text.ts';

interface Props {
  /** The form's accessible name. */
  label: string;
  title: string;
  /** The fields that only this form has, above the shared ones. */
  top: Snippet;
  draft: RevisionDraft;
  /** The period the draft opened with. */
  original: Period;
  /** Every tag; empty until they load. */
  tags: readonly TagInfo[];
  onchange: (draft: RevisionDraft) => void;
  /** Whether the draft was stored, with `warnings`, and only waits to be closed. */
  stored?: boolean;
  warnings?: readonly string[];
  /** Why the form does not save. */
  problem: string | undefined;
  /** What the submit button says. */
  submit: string;
  saving: boolean;
  /** Whether something outside the shared fields prevents a save. */
  blocked?: boolean;
  onsubmit: () => void;
  oncancel: () => void;
}

/** The fields of a budget's revision, and the buttons that end the edit. */
const {
  label,
  title,
  top,
  draft,
  original,
  tags,
  onchange,
  stored = false,
  warnings = [],
  problem,
  submit,
  saving,
  blocked = false,
  onsubmit,
  oncancel,
}: Props = $props();

const currencies = useCurrencies();
const disabled = $derived(saving || stored);
const target = $derived(previewTarget(draft.target));
const readable = $derived(!('error' in target) && !('error' in readPeriod(draft.period)));
const evaluated = $derived.by((): Amount | null => {
  if ('error' in target || target.value === null) return null;
  return { value: target.value, currency_code: draft.currency };
});
const codes = $derived(
  [...new Set([draft.currency, ...currencies.list.map(({ code }) => code)])].sort(),
);

function set(patch: Partial<RevisionDraft>) {
  onchange({ ...draft, ...patch });
}
</script>

<section aria-label={label}>
  <div class="title">{title}</div>
  {@render top()}

  <label class="row">
    <span class="label">Name</span>
    <input
      type="text"
      {disabled}
      value={draft.name}
      oninput={({ currentTarget: { value } }) => set({ name: value })}
    >
  </label>

  <div class="row">
    <span class="label">Target</span>
    <input
      type="text"
      aria-label="target amount"
      {disabled}
      value={draft.target}
      oninput={({ currentTarget: { value } }) => set({ target: value })}
    >
    <select
      class="currency"
      aria-label="target currency"
      {disabled}
      bind:value={() => draft.currency, (currency) => set({ currency })}
    >
      {#each codes as code (code)}
        <option>{code}</option>
      {/each}
    </select>
  </div>
  {#if 'error' in target}
    <p class="note bad" role="alert">{target.error}</p>
  {:else if evaluated !== null}
    <p class="note">= {moneyText(evaluated, currencies.list)}</p>
  {/if}

  <label class="row">
    <span class="label">Intent</span>
    <select {disabled} bind:value={() => draft.intent, (intent) => set({ intent })}>
      {#each Object.entries(INTENT_LABELS) as [intent, text] (intent)}
        <option value={intent}>{text}</option>
      {/each}
    </select>
  </label>

  <div class="row">
    <span class="label">Period</span>
    <PeriodEditor
      draft={draft.period}
      {original}
      {disabled}
      onchange={(period) => set({ period })}
    />
  </div>

  <label class="row">
    <span class="label">Rollover</span>
    <select {disabled} bind:value={() => draft.rollover, (rollover) => set({ rollover })}>
      {#each Object.entries(ROLLOVER_LABELS) as [rollover, text] (rollover)}
        <option value={rollover}>{text}</option>
      {/each}
    </select>
  </label>

  <div class="row">
    <span class="label">Tag filter</span>
    <TagFilterSelect
      selected={draft.tag}
      known={tags}
      {disabled}
      onchange={(tag) => set({ tag })}
    />
  </div>

  {#if problem !== undefined && !stored}
    <p class="bad" role="alert">{problem}</p>
  {/if}
  {#if warnings.length > 0}
    <div class="warnings" role="status">
      <!-- Two warnings can be equal, and they never change. -->
      {#each warnings as text, i (i)}
        <p>{text}</p>
      {/each}
    </div>
  {/if}

  <div class="buttons">
    <button
      type="button"
      class="submit"
      disabled={saving || (!stored && (blocked || !readable))}
      onclick={onsubmit}
    >
      {#if saving}
        Saving…
      {:else}
        {stored ? 'Done' : submit}
      {/if}
    </button>
    {#if !stored}
      <button type="button" disabled={saving} onclick={oncancel}>Cancel</button>
    {/if}
  </div>
</section>

<style lang="scss">
@use 'form';

section {
  border: 1px solid var(--bc-accent);
  border-radius: var(--bc-radius-card);
  padding: var(--bc-space-3);
  background: var(--bc-surface-accent);
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-2);
}

.title {
  font-size: var(--bc-text-eyebrow);
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--bc-ink-soft);
}

.row { @include form.row; }
.label { @include form.label; }

.row > input,
.row > select { @include form.box; }

.row > .currency { max-width: 84px; }

p {
  margin: 0;
  font-size: var(--bc-text-caption);
}

.note {
  @include form.note;
  color: var(--bc-ink-soft);
}

.bad { color: var(--bc-bad); }
.warnings { color: var(--bc-warn); }

.buttons {
  display: flex;
  gap: var(--bc-space-2);
}

button { @include form.button; }

.submit {
  border-color: var(--bc-accent);
  background: var(--bc-accent);
  color: var(--bc-bg);
}
</style>
