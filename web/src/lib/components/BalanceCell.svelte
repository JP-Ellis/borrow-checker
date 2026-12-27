<script module lang="ts">
import type { Amount } from '#lib/api/generated/contract.ts';
import { type BalanceAxis, barGeometry } from './balance-geometry.ts';

export interface Balance {
  amount: Amount;
  /** Shared by every row of one commodity. */
  axis: BalanceAxis;
}
</script>

<script lang="ts">
import { amountTone, displayMetaFor } from '#lib/display-meta.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { formatAmount } from '#lib/wasm.ts';

/**
 * A running balance over a bar that fills from the zero line. `null` shows a
 * dash, for a balance that is hidden or spans commodities.
 */
const { balance }: { balance: Balance | null } = $props();

const currencies = useCurrencies();

const shown = $derived.by(() => {
  if (balance === null) return null;
  const { amount, axis } = balance;
  const meta = displayMetaFor(amount.currency_code, currencies.list);
  const text = formatAmount(amount, meta, 'standard');
  return {
    text,
    label: `balance ${text} ${amount.currency_code}`,
    tone: amountTone(amount.value),
    bar: barGeometry(amount.value, axis),
  };
});
</script>

{#if shown === null}
  <span class="cell" data-testid="balance-cell" data-empty="true">
    <span class="text neutral">—</span>
  </span>
{:else}
  <!-- biome-ignore lint/a11y/useAriaPropsSupportedByRole: a reader that honours it hears what the figure is -->
  <span class="cell" data-testid="balance-cell" aria-label={shown.label}>
    <span class="layer" aria-hidden="true">
      <!-- An axis that ends at zero has the cell's edge as its zero line. -->
      {#if shown.bar.zero > 0 && shown.bar.zero < 100}
        <span class="zero" style:left={`${shown.bar.zero}%`}></span>
      {/if}
      <span
        class={['bar', shown.tone]}
        style:left={`${shown.bar.left}%`}
        style:width={`${shown.bar.width}%`}
      ></span>
    </span>
    <span class={['text', shown.tone]}>{shown.text}</span>
  </span>
{/if}

<style lang="scss">
.cell {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  min-width: 0;
  height: 100%;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.012em;
  text-align: right;
}

.layer {
  position: absolute;
  inset: 0;
  pointer-events: none;
}

.zero {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 1px;
  background: var(--bc-ink-dim);
}

.bar {
  position: absolute;
  top: 15%;
  bottom: 15%;
  opacity: 0.22;
  border-radius: 1px;
  background: currentColor;
  transition:
    left var(--bc-duration-fast) var(--bc-ease-out),
    width var(--bc-duration-fast) var(--bc-ease-out);

  /* Zero has no bar to colour. */
  &.neutral { background: transparent; }
}

.text {
  position: relative;
  padding: 0 var(--bc-space-1);
}

.positive { color: var(--bc-good); }
.negative { color: var(--bc-bad); }
.neutral { color: var(--bc-ink-mute); }
</style>
