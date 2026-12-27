<script lang="ts">
import type { Posting } from '#lib/api/generated/contract.ts';
import { displayMetaFor } from '#lib/display-meta.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { quoteText } from '#lib/wasm.ts';
import { amountsText, derivedAmounts, storedAmount } from './amounts.ts';

/** Postings as text, for a transaction whose legs cannot be edited. */
const { postings }: { postings: readonly Posting[] } = $props();

const currencies = useCurrencies();

function text({ amount, price }: Posting): string {
  const stored = storedAmount(amount);
  const shown = amountsText(stored ? [stored] : derivedAmounts(amount), currencies.list) || '—';
  if (price === null) return shown;
  const { currency_code } = 'per_unit' in price ? price.per_unit : price.total;
  return `${shown} ${quoteText(price, displayMetaFor(currency_code, currencies.list))}`;
}
</script>

<ul aria-label="postings" data-testid="reversal-postings">
  {#each postings as posting (posting.id)}
    <li>
      <span class="account">{posting.account.name}</span>
      <span class="amounts">{text(posting)}</span>
    </li>
  {/each}
</ul>

<style lang="scss">
ul {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-4);
  margin: 0;
  /* The posting editor's gutter. */
  padding: 0 0 0 calc(40px + var(--bc-space-3));
  list-style: none;
}

li {
  display: flex;
  justify-content: space-between;
  gap: var(--bc-space-4);
}

.account {
  min-width: 0;
  overflow-wrap: anywhere;
}

.amounts {
  flex-shrink: 0;
  text-align: end;
  font-family: var(--bc-font-mono);
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.012em;
}
</style>
