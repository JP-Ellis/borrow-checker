<script lang="ts">
import type { Period } from '#lib/api/generated/contract.ts';
import { useSettings } from '#lib/stores/settings.svelte.ts';
import { type PeriodDraft, type PeriodKind, readPeriod, switchPeriod } from '#lib/wasm.ts';

interface Props {
  draft: PeriodDraft;
  /** The stored period, whose fields return with its kind. */
  original: Period;
  onchange: (draft: PeriodDraft) => void;
  disabled?: boolean;
}

/** Edits a budget's period: its kind, and the fields that kind takes. */
const { draft, original, onchange, disabled = false }: Props = $props();

const KINDS: readonly PeriodKind[] = [
  'daily',
  'weekly',
  'fortnightly',
  'monthly',
  'quarterly',
  'calendar_year',
  'financial_year',
  'financial_quarter',
  'custom',
];

type Field = [key: Exclude<keyof PeriodDraft, 'kind'>, label: string];
const START: readonly Field[] = [
  ['start_month', 'start month'],
  ['start_day', 'start day'],
];
const FIELDS: Partial<Record<PeriodKind, readonly Field[]>> = {
  fortnightly: [['anchor', 'anchor']],
  financial_year: START,
  financial_quarter: START,
  custom: [
    ['months', 'months'],
    ['weeks', 'weeks'],
    ['days', 'days'],
  ],
};

const settings = useSettings();
const read = $derived(readPeriod(draft));

function choose(kind: PeriodKind) {
  onchange(switchPeriod(draft, kind, original, settings.periodDefaults));
}
</script>

<div class="editor">
  <select aria-label="period kind" {disabled} bind:value={() => draft.kind, choose}>
    {#each KINDS as kind (kind)}
      <option value={kind}>{kind.replaceAll('_', ' ')}</option>
    {/each}
  </select>
  {#if FIELDS[draft.kind] !== undefined}
    <div class="fields">
      {#each FIELDS[draft.kind] as [key, label] (key)}
        <label>
          {label}
          <input
            type={key === 'anchor' ? 'date' : 'text'}
            inputmode={key === 'anchor' ? undefined : 'numeric'}
            {disabled}
            value={draft[key]}
            oninput={({ currentTarget: { value } }) => onchange({ ...draft, [key]: value })}
          >
        </label>
      {/each}
    </div>
  {/if}
  {#if 'error' in read}
    <p role="alert">{read.error}</p>
  {/if}
</div>

<style lang="scss">
@use 'form';

.editor {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-2);
}

.fields {
  display: flex;
  flex-wrap: wrap;
  gap: var(--bc-space-2);
}

label {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
  color: var(--bc-ink-soft);
  font-size: var(--bc-text-caption);
}

input,
select { @include form.box; }

p {
  margin: 0;
  color: var(--bc-bad);
  font-size: var(--bc-text-caption);
}
</style>
