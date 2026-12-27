<script lang="ts">
import type { BalanceCheckInfo } from '#lib/api/generated/contract.ts';
import { balanceCheckLine } from './model.ts';

/** One line per balance check that found no difference. */
const { checks }: { checks: readonly BalanceCheckInfo[] } = $props();

const lines = $derived(checks.map(balanceCheckLine).filter((line) => line !== null));
</script>

{#if lines.length > 0}
  <ul data-testid="import-balance-checks">
    {#each lines as line, i (i)}
      <li>{line}</li>
    {/each}
  </ul>
{/if}

<style lang="scss">
@use 'import';

ul { @include import.caption-list; }
</style>
