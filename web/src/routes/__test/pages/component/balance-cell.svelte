<script lang="ts">
import type { DecimalString } from '#lib/api/generated/contract.ts';
import BalanceCell, { type Balance } from '#lib/components/BalanceCell.svelte';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';

provideCurrencies({ list: [], refresh: () => {} });

function aud(value: string, lo: string, hi: string): Balance {
  return {
    amount: { value: value as DecimalString, currency_code: 'AUD' },
    axis: [lo as DecimalString, hi as DecimalString],
  };
}

const CASES: readonly [label: string, balance: Balance | null][] = [
  ['straddle −120', aud('-120.00', '-150.00', '100.00')],
  ['straddle +80', aud('80.00', '-150.00', '100.00')],
  ['all positive 50/200', aud('50.00', '0', '200.00')],
  ['all negative −50/−200', aud('-50.00', '-200.00', '0')],
  ['degenerate 0', aud('0.00', '0', '0')],
  ['mixed commodity', null],
];
</script>

<div class="showcase">
  {#each CASES as [label, balance] (label)}
    <div class="case">
      <span class="label">{label}</span>
      <BalanceCell {balance} />
    </div>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 24px;
  max-width: 480px;
}

/* The register's balance column is 150px wide. */
.case {
  display: grid;
  grid-template-columns: minmax(0, 200px) 150px;
  gap: 16px;
  align-items: center;
  height: 32px;
}

.label {
  font-family: var(--bc-font-mono);
  font-size: 12px;
  color: var(--bc-ink-mute);
}
</style>
