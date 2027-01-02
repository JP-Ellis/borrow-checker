/** The colour of each label in a report's charts. */
import type { ReportCell, ReportChart, ReportDocument } from '#lib/api/generated/contract.ts';

/** How many `--bc-series-N` tokens there are. */
export const SERIES_COUNT = 6;

/** The plain text of a cell that names a share. It is the share's key in {@link seriesTokens}. */
export function shareKey(cell: ReportCell): string {
  if (cell === 'empty') return '';
  if ('amount' in cell) return `${cell.amount.value} ${cell.amount.currency_code}`;
  return Object.values(cell)[0] ?? '';
}

/** What a chart gives one colour each: its shares, or else its series. */
function chartLabels({ kind, series }: ReportChart): string[] {
  return kind === 'pie' || kind === 'split_bar'
    ? series.flatMap(({ points }) => points.map(({ x }) => shareKey(x)))
    : series.map(({ label }) => label);
}

/**
 * The series token of each label, by first appearance across the document's
 * charts. The tokens repeat after {@link SERIES_COUNT} labels.
 */
export function seriesTokens(document: ReportDocument): Map<string, string> {
  const labels = document.sections
    .flatMap(({ blocks }) => blocks)
    .flatMap((block) => ('chart' in block ? chartLabels(block.chart) : []));
  return new Map(
    [...new Set(labels)].map((label, i) => [label, `--bc-series-${(i % SERIES_COUNT) + 1}`]),
  );
}
