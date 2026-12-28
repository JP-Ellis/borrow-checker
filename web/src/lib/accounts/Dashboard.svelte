<script module lang="ts">
import type { GetAccountSparklineArgs, Period, SparkPoint } from '#lib/api/generated/contract.ts';

const UNITS: Partial<Record<Period['type'], string>> = {
  daily: 'Days',
  weekly: 'Weeks',
  monthly: 'Months',
  quarterly: 'Quarters',
  calendar_year: 'Years',
};

/** Names what a chart covers, so an outdated one never carries the new range. */
function chartTitle(
  args: Pick<GetAccountSparklineArgs, 'count' | 'period' | 'filter'> | undefined,
  points: readonly SparkPoint[],
): string {
  if (args?.period == null) return 'Cash Flow';
  const filtered = args.filter === null ? '' : ', filtered';
  const archived = points.some((point) => point.includes_archived) ? ', includes archived' : '';
  const marker = `${filtered}${archived}`;
  if (args.count === 0) return `Cash Flow (Empty Range${marker})`;
  return `Cash Flow (Last ${args.count} ${UNITS[args.period.type] ?? 'Periods'}${marker})`;
}
</script>

<script lang="ts">
import { on } from 'svelte/events';
import { type AccountNode, type AccountStats, call } from '#lib/api/generated/contract.ts';
import { loadErrorText } from '#lib/load-error.ts';
import { today } from '#lib/period.ts';
import { type Resource, resource } from '#lib/resource.svelte.ts';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import { queryFacts, sparklineBuckets, windowLabel } from '#lib/wasm.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import DashboardView from './DashboardView.svelte';
import { type StatsKey, shownCommodity } from './register-query.ts';

interface Props {
  node: AccountNode;
  /** The "include sub-accounts" toggle. */
  include: { on: boolean };
  /** The figures of `node`, which the page's other parts share. */
  stats: Pick<Resource<StatsKey, AccountStats>, 'value' | 'valueKey' | 'error' | 'busy'>;
}

/**
 * One account's figures, cash flow and actions. What it shows while a new
 * request runs is marked busy, and another account's is never shown.
 */
const { node, include, stats }: Props = $props();

const filter = useFilter();
const writes = useWriteEpoch();
const query = $derived(filter.filter.query ?? '');
const facts = $derived(queryFacts(query));
/** The text a refused filter's error quotes: the requests carry no dates. */
const sent = $derived(facts.membership ?? '');

const figures = $derived(
  stats.error === undefined && stats.valueKey?.args.account_id === node.id
    ? stats.value
    : undefined,
);

/** What the figures cover. A query's own dates take over from the window. */
const range = $derived.by(() => {
  if (facts.sets_dates) return 'filter dates';
  const { window } = filter;
  return window.kind === 'all_time' ? 'all time' : windowLabel(window.period, window.start);
});

// MARK: Cash flow

/** Unset until the figures say how far back all time goes, or fail to. */
const chartArgs = $derived.by((): GetAccountSparklineArgs | undefined => {
  if (figures === undefined && stats.error === undefined) return undefined;
  const first = figures?.first_activity ?? null;
  return {
    account_id: node.id,
    commodity: shownCommodity(node, include.on),
    include_descendants: include.on,
    ...sparklineBuckets(query, filter.window, first, today()),
    filter:
      facts.membership === null
        ? null
        : { query: facts.membership, date_from: null, date_until: null },
  };
});

const chart = resource(
  () => chartArgs && { args: chartArgs, writes: writes.value },
  async ({ args }) => (args.count === 0 ? [] : (await call('get_account_sparkline', args)).value),
);
const drawn = $derived(
  chart.error === undefined && chart.valueKey?.args.account_id === node.id
    ? chart.valueKey.args
    : undefined,
);
const points = $derived((drawn && chart.value) ?? []);

// MARK: Details

const detail = resource(
  () => ({ args: { id: node.id }, writes: writes.value }),
  async ({ args }) => (await call('get_account_detail', args)).value,
);

// Another window may have changed the ledger.
$effect(() =>
  on(window, 'focus', () => {
    chart.refetch();
    detail.refetch();
  }),
);
</script>

<DashboardView
  {node}
  {include}
  {range}
  stats={{
    value: figures,
    error: stats.error && loadErrorText("Couldn't load the account's figures", stats.error, sent),
    busy: stats.busy,
  }}
  chart={{
    title: chartTitle(drawn ?? chartArgs, points),
    points,
    error: chart.error && loadErrorText("Couldn't load the cash flow", chart.error, sent),
    busy: chart.busy,
  }}
  detail={{
    value:
      detail.error === undefined && detail.valueKey?.args.id === node.id ? detail.value : undefined,
    failed: detail.error !== undefined,
    outdated: detail.valueKey?.writes !== writes.value,
  }}
/>
