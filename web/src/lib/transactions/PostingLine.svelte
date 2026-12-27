<script lang="ts">
import type { AccountRef, Amount, TagInfo } from '#lib/api/generated/contract.ts';
import AccountPicker from '#lib/components/AccountPicker.svelte';
import MetaEditor from '#lib/components/MetaEditor.svelte';
import TagPicker from '#lib/components/TagPicker.svelte';
import { amountTone } from '#lib/display-meta.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { liftCostBlock, type SettledLeg } from '#lib/wasm.ts';
import { amountsText } from './amounts.ts';
import CostChip from './CostChip.svelte';
import type { DraftLeg } from './draft.ts';
import SpreadChip from './SpreadChip.svelte';

interface Props {
  leg: DraftLeg;
  /** What the leg's amount and cost read as. */
  reading: SettledLeg | undefined;
  /** What a blank amount stands for, one per commodity. */
  inferred: readonly Amount[];
  /** The transaction's date as typed. */
  date: string;
  accounts: readonly AccountRef[];
  /** The currency an account holds, for a leg that has none yet. */
  currencyOf: (account: string) => string | undefined;
  /** The currency a new metadata amount starts in. */
  defaultCurrency: string;
  tags: { known: readonly TagInfo[]; add: (tag: TagInfo) => void };
  /** Whether the list's filter leaves the leg out. */
  dimmed: boolean;
  /** Whether a warning about the last save names the leg's account. */
  warned: boolean;
  onchange: (change: Partial<DraftLeg>) => void;
  onremove: () => void;
}

/** One leg of a transaction form. */
const {
  leg,
  reading,
  inferred,
  date,
  accounts,
  currencyOf,
  defaultCurrency,
  tags,
  dimmed,
  warned,
  onchange,
  onremove,
}: Props = $props();

const currencies = useCurrencies();

const units = $derived.by(() => {
  if (reading?.state === 'stated') return reading.amount;
  return reading?.state === 'invalid' ? reading.units : null;
});
const tone = $derived(units === null ? 'neutral' : amountTone(units.value));

/** What a leg with a price or cost adds to the balance, or why it cannot be read. */
const hint = $derived.by((): { text: string; bad: boolean } | null => {
  if (reading === undefined || reading.state === 'elided') return null;
  if (reading.state === 'invalid') return { text: reading.error, bad: true };
  const { price, cost, weight } = reading;
  if (price === null && cost === null) return null;
  if (weight === null) return { text: 'amount overflows', bad: true };
  const suffix = price !== null && cost !== null ? ' at cost' : '';
  return { text: `= ${amountsText([weight], currencies.list)}${suffix}`, bad: false };
});

let addingFields = $state(false);
const fields = $derived(addingFields || leg.metadata.length > 0);

function pick(account: AccountRef) {
  onchange({ account, currency: leg.currency || (currencyOf(account.id) ?? '') });
}

/** A cost block typed or pasted with the amount moves to the cost editor. */
function typeAmount(text: string) {
  onchange(liftCostBlock(text) ?? { amount: text });
}
</script>

<div class="line {tone}" data-testid="posting-row" data-dimmed={dimmed} data-warned={warned}>
  <div class="flow"></div>
  <div class="about">
    <div class="account">
      <AccountPicker
        {accounts}
        account={leg.account}
        bind:text={() => leg.accountText, (accountText) => onchange({ accountText })}
        onpick={pick}
      />
      {#if warned}
        <span class="mark" role="img" aria-label="warning" title="A save warning names this account"
          >⚠</span
        >
      {/if}
    </div>
    <div class="extras">
      <TagPicker
        tags={leg.tags}
        known={tags.known}
        onchange={(chosen) => onchange({ tags: chosen })}
        oncreated={tags.add}
        compact
      />
      <CostChip
        cost={leg.cost}
        offered={leg.amount.trim() !== ''}
        onchange={(cost) => onchange({ cost })}
      />
      {#if fields}
        <MetaEditor
          rows={leg.metadata}
          onchange={(metadata) => onchange({ metadata })}
          {accounts}
          defaultCommodity={defaultCurrency}
        />
      {:else}
        <button
          type="button"
          class="tool"
          onclick={() => {
            addingFields = true;
          }}
        >
          + field
        </button>
      {/if}
      <SpreadChip {leg} {date} {onchange} />
    </div>
  </div>
  <div class="amount">
    <input
      class={[inferred.length > 0 && 'inferred']}
      bind:value={() => leg.amount, typeAmount}
      placeholder={amountsText(inferred, currencies.list)}
      aria-label="amount"
      data-testid="posting-amount"
    >
    {#if hint !== null}
      <span class={['hint', hint.bad && 'bad']} data-testid="posting-weight">{hint.text}</span>
    {/if}
  </div>
  <button type="button" class="remove" aria-label="remove posting" onclick={onremove}>×</button>
</div>

<style lang="scss">
@use 'chip-editor';
@use 'field';

.line {
  --tool-opacity: 0;
  display: grid;
  grid-template-columns: 40px 1fr 200px 20px;
  gap: var(--bc-space-3);
  align-items: baseline;
  padding: var(--bc-space-2) 0;

  &:hover,
  &:focus-within { --tool-opacity: 1; }

  /* The leg stays as editable as the others. */
  &[data-dimmed='true'] { opacity: 0.45; }
}

/* Below this the account would have no room beside the amount. */
@container txform (max-width: 559px) {
  .line {
    grid-template-areas:
      'flow about  remove'
      'flow amount remove';
    grid-template-columns: 8px minmax(0, 1fr) 20px;
    row-gap: var(--bc-space-1);
  }

  .flow { grid-area: flow; }
  .about { grid-area: about; }
  .amount { grid-area: amount; }
  .remove { grid-area: remove; }
}

.flow {
  align-self: center;
  justify-self: center;
  width: 3px;
  height: 16px;
  border-radius: var(--bc-space-05);
  background: var(--bc-border-strong);
}

.positive .flow { background: var(--bc-good); }
.negative .flow { background: var(--bc-bad); }

.about {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
  min-width: 0;
}

.account {
  display: flex;
  align-items: baseline;
  gap: var(--bc-space-2);
}

.mark {
  color: var(--bc-warn);
  font-size: var(--bc-text-caption);
}

.extras {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-2);
}

.tool { @include chip-editor.tool; }

.amount {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: var(--bc-space-05);

  input {
    @include field.field;
    @include field.number;
    width: 100%;
    text-align: right;
  }
}

.inferred {
  color: var(--bc-ink-dim);
  font-style: italic;
}

.hint {
  color: var(--bc-ink-dim);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.bad {
  color: var(--bc-warn);
  /* A reason can be longer than the column. */
  white-space: normal;
  text-align: end;
  overflow-wrap: anywhere;
}

.remove {
  align-self: center;
  justify-self: center;
  border: none;
  background: none;
  color: var(--bc-bad);
  opacity: calc(var(--tool-opacity) * 0.6);
  transition: opacity var(--bc-duration-fast);
  cursor: pointer;
}
</style>
