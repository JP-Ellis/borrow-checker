<script lang="ts">
import type { ReportStat } from '#lib/api/generated/contract.ts';
import StatCard from '#lib/components/StatCard.svelte';
import StatCards from '#lib/components/StatCards.svelte';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { cellText, needsAttention } from './cell.ts';

/** A report's headline figures. A figure that is missing shows a dash. */
const { stats }: { stats: readonly ReportStat[] } = $props();

const currencies = useCurrencies();
</script>

<StatCards count={stats.length}>
  {#each stats as { label, value, tone }, i (i)}
    <StatCard
      {label}
      value={value === 'empty' ? '—' : cellText(value, currencies.list)}
      {tone}
      marked={needsAttention(tone)}
    />
  {/each}
</StatCards>
