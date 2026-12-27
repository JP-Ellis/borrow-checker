<script lang="ts">
import type { Amount, PostingAmount, Transaction } from '#lib/api/generated/contract.ts';
import Num from '#lib/components/Num.svelte';

/** What an expanded row shows: the description and every leg as stored. */
const { transaction }: { transaction: Transaction } = $props();

/** An elided leg takes what the others leave over, in one amount per commodity. */
function amounts(amount: PostingAmount): readonly Amount[] {
  if (amount === 'Ambiguous') return [];
  return 'Stored' in amount ? [amount.Stored] : amount.Derived;
}
</script>

<div class="detail">
  {#if transaction.description !== ''}
    <p>{transaction.description}</p>
  {/if}
  <ul aria-label="postings">
    {#each transaction.postings as { id, account, amount } (id)}
      <li>
        <span class="account">{account.name}</span>
        <span class="amounts">
          {#each amounts(amount) as money (money.currency_code)}
            <Num {money} />
          {:else}
            —
          {/each}
        </span>
      </li>
    {/each}
  </ul>
</div>

<style lang="scss">
.detail {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-4);
  padding: var(--bc-space-5) var(--bc-space-7);
  border-bottom: 1px solid var(--bc-border);
  background: var(--bc-surface);
  font-size: var(--bc-text-body);
}

p {
  margin: 0;
  color: var(--bc-ink-soft);
}

ul {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-2);
  margin: 0;
  padding: 0;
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
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  flex-shrink: 0;
}
</style>
