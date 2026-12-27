<script lang="ts">
import type { Amount } from '#lib/api/generated/contract.ts';
import { amountTone, displayMetaFor } from '#lib/display-meta.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { formatAmount } from '#lib/wasm.ts';

/** An amount in the browser's locale, coloured by its sign. */
const { money }: { money: Amount } = $props();

const currencies = useCurrencies();
const meta = $derived(displayMetaFor(money.currency_code, currencies.list));
</script>

<span class={['num', amountTone(money.value)]}>{formatAmount(money, meta, 'standard')}</span>

<style lang="scss">
.num {
  font-family: var(--bc-font-mono);
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.2px;
}

.positive { color: var(--bc-good); }
.negative { color: var(--bc-bad); }
.neutral { color: var(--bc-ink); }
</style>
