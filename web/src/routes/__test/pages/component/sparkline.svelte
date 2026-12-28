<script lang="ts">
import type { SparkPoint } from '#lib/api/generated/contract.ts';
import Sparkline from '#lib/components/Sparkline.svelte';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import Specimen from '../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });

function point(label: string, inflow: string, outflow: string): SparkPoint {
  return { label, inflow: amount(inflow), outflow: amount(outflow), includes_archived: false };
}

const MONTHS = [
  point('nov', '9000.00', '6800.00'),
  point('dec', '9150.00', '7100.00'),
  point('jan', '9050.00', '6950.00'),
  point('feb', '9100.00', '7000.00'),
  point('mar', '9080.00', '6880.00'),
  point('apr', '9100.00', '6900.00'),
];

/** Outflow every day, and inflow on weekdays. */
const DAYS = Array.from({ length: 30 }, (_, i) => {
  const day = i + 1;
  const inflow = day % 7 < 2 ? 0 : 110 + ((day * 3) % 40);
  return point(String(day).padStart(2, '0'), String(inflow), String(80 + ((day * 7) % 30)));
});

const SPECIMENS = [
  {
    caption: 'typical — 6 months of inflow vs outflow',
    title: 'Cash Flow (Last 6 Months)',
    points: MONTHS,
  },
  {
    caption: 'single point — degenerate case',
    title: 'Cash Flow (April)',
    points: [point('apr', '5000.00', '5000.00')],
  },
  { caption: 'empty — no data points', title: 'Cash Flow (Last 6 Months)', points: [] },
  {
    caption: 'flat — all equal values (midpoint rendering)',
    title: 'Cash Flow (Q1)',
    points: ['jan', 'feb', 'mar'].map((label) => point(label, '8000.00', '8000.00')),
  },
  {
    caption: 'dense — 30 daily points, weekends have no inflow',
    title: 'Daily Flow (August)',
    points: DAYS,
  },
];
</script>

<div class="showcase">
  {#each SPECIMENS as { caption, title, points } (caption)}
    <Specimen {caption}><Sparkline {title} {points} /></Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}
</style>
