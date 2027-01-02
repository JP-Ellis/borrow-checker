<script lang="ts">
import type {
  DecimalString,
  ReportCell,
  ReportChart,
  ReportTable as Table,
} from '#lib/api/generated/contract.ts';
import ReportTable from '../ReportTable.svelte';

interface Props {
  chart: ReportChart;
  /** The name of the chart, which tells its summary from that of another. */
  name: string;
}

/** The figures of a chart as a table that starts folded, with a column per series. */
const { chart, name }: Props = $props();

const table = $derived.by((): Table => {
  const { series, unit } = chart;
  const value = (y: DecimalString): ReportCell =>
    unit === null ? { number: y } : { amount: { value: y, currency_code: unit } };
  const length = Math.max(0, ...series.map(({ points }) => points.length));
  return {
    title: null,
    columns: [
      { label: '', align: 'start' },
      ...series.map(({ label }) => ({ label: label || '—', align: 'end' as const })),
    ],
    rows: Array.from({ length }, (_, i) => ({
      cells: [
        series.find(({ points }) => i < points.length)?.points[i]?.x ?? 'empty',
        ...series.map(({ points }) => {
          const point = points[i];
          return point === undefined ? 'empty' : value(point.y);
        }),
      ],
      tone: 'neutral',
      target: null,
    })),
    footer: null,
  };
});
</script>

<details>
  <summary aria-label={`Data, ${name}`}>Data</summary>
  <ReportTable {table} ontarget={() => {}} />
</details>

<style lang="scss">
@use 'mixins/focus';

summary {
  width: fit-content;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-soft);
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring; }
}

details[open] summary { margin-block-end: var(--bc-space-3); }
</style>
