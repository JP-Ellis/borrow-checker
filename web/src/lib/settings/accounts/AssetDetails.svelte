<script lang="ts">
import { untrack } from 'svelte';
import type { Amount } from '#lib/api/generated/contract.ts';
import DateField from '#lib/components/DateField.svelte';
import { markedText } from '#lib/wasm.ts';
import {
  type AccountFields,
  hasRate,
  type Money,
  type Policy,
  readCost,
  readRate,
} from './fields.ts';

interface Props {
  fields: AccountFields;
  /** The cost the server holds. */
  stored: Amount | null;
  money: Money;
  onedit: (fields: Partial<AccountFields>) => void;
}

/** How an asset was acquired. It starts open when something is recorded. */
const { fields, stored, money, onedit }: Props = $props();

const POLICIES: readonly [value: Policy | '', label: string][] = [
  ['', '(no policy)'],
  ['none', 'none'],
  ['straight_line', 'straight line'],
  ['declining_balance', 'declining balance'],
];

const cost = $derived(readCost(fields.cost, fields.commodity_codes, money, stored));
/** The cost a save would store, when the box does not already say it. */
const reading = $derived.by(() => {
  if (!cost.value) return undefined;
  const text = markedText(cost.value, money.currencies);
  return text === fields.cost ? undefined : text;
});
const rateError = $derived(hasRate(fields.policy) ? readRate(fields.rate).error : undefined);
let open = $state(
  untrack(() => fields.acquired !== null || fields.cost !== '' || fields.policy !== null),
);

function setPolicy(value: string) {
  onedit({ policy: POLICIES.find(([policy]) => policy !== '' && policy === value)?.[0] || null });
}
</script>

<details bind:open>
  <summary>
    Asset details{#if cost.error !== undefined || rateError !== undefined}
      <span class="error">— cannot be saved</span>
    {/if}
  </summary>
  <div class="boxes">
    <DateField
      label="acquired"
      value={fields.acquired}
      onchange={(acquired) => onedit({ acquired })}
    />
    <input
      class="cost"
      inputmode="decimal"
      aria-label="cost"
      placeholder="cost"
      aria-invalid={cost.error !== undefined}
      value={fields.cost}
      oninput={({ currentTarget }) => onedit({ cost: currentTarget.value })}
    >
    {#if cost.error !== undefined}
      <span class="error" role="alert">{cost.error}</span>
    {:else if reading !== undefined}
      <span class="reading" data-testid="cost-reading">= {reading}</span>
    {/if}
    <select
      aria-label="depreciation"
      value={fields.policy ?? ''}
      onchange={({ currentTarget }) => setPolicy(currentTarget.value)}
    >
      {#each POLICIES as [value, label] (value)}
        <option {value}>{label}</option>
      {/each}
    </select>
    {#if hasRate(fields.policy)}
      <input
        inputmode="decimal"
        aria-label="annual rate"
        title="annual rate as a fraction, e.g. 0.25"
        aria-invalid={rateError !== undefined}
        value={fields.rate}
        oninput={({ currentTarget }) => onedit({ rate: currentTarget.value })}
      >
      {#if rateError !== undefined}
        <span class="error" role="alert">{rateError}</span>
      {/if}
    {/if}
  </div>
</details>

<style lang="scss">
@use 'accounts';
@use 'mixins/focus';

summary {
  cursor: pointer;
  color: var(--bc-ink-dim);
  font-size: var(--bc-text-caption);

  &:focus-visible { @include focus.focus-ring(2px); }

  .error { margin-inline-start: var(--bc-space-1); }
}

.boxes {
  margin-top: var(--bc-space-1);
  display: flex;
  align-items: center;
  gap: var(--bc-space-1);
}

input,
select { @include accounts.field; }

input {
  width: 9ch;
  text-align: end;

  &.cost { width: 14ch; }

  &[aria-invalid='true'] { border-color: var(--bc-bad); }
}

.reading {
  color: var(--bc-ink-dim);
  font-size: var(--bc-text-caption);
  white-space: nowrap;
}

.error { @include accounts.error; }
</style>
