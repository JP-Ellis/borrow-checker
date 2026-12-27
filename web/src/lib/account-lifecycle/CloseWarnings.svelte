<script lang="ts">
import type { ClosePreviewDto, IsoDate } from '#lib/api/generated/contract.ts';
import Num from '#lib/components/Num.svelte';
import { postingsAfter } from './preview.ts';

/** The balances an account would close with on `on`, and its later postings. */
const { preview, on }: { preview: ClosePreviewDto; on: IsoDate } = $props();

const late = $derived(postingsAfter(preview.postings_after, on));
</script>

{#if preview.balances.length > 0}
  <p>non-zero balances on {on}</p>
  <ul aria-label="balances">
    {#each preview.balances as [account, amounts] (account.id)}
      <li>
        <span class="path">{account.name}</span>
        <span class="amounts">
          {#each amounts as money (money.currency_code)}
            <Num {money} />
          {/each}
        </span>
      </li>
    {/each}
  </ul>
{/if}
{#if late !== null}
  <p>{late}</p>
{/if}

<style lang="scss">
p { color: var(--bc-warn); }

ul {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
  padding-left: var(--bc-space-5);
}

li {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: var(--bc-space-3);
}

.path { color: var(--bc-ink); }

.amounts {
  display: flex;
  gap: var(--bc-space-2);
}
</style>
