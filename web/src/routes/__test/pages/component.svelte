<script lang="ts">
import CardIndex from '../CardIndex.svelte';

const CARDS = [
  {
    title: 'AccountLifecycle',
    path: '/__test/component/account-lifecycle',
    description: 'Close and archive previews: cascade, balances, late postings, failures.',
  },
  {
    title: 'AccountPicker',
    path: '/__test/component/account-picker',
    description: 'Account autocomplete with substring filtering.',
  },
  {
    title: 'Chip',
    path: '/__test/component/chip',
    description: 'Removable chip atom and ChipRow wrapper.',
  },
  {
    title: 'DateField',
    path: '/__test/component/date-field',
    description: 'A date box: filled, empty and outlined.',
  },
  {
    title: 'FilterChips',
    path: '/__test/component/filter-chips',
    description: 'Removable chips, one per top-level term of the global filter query.',
  },
  {
    title: 'CommandPalette',
    path: '/__test/component/command-palette',
    description: 'The query editor: highlighting, hints and suggestions.',
  },
  {
    title: 'MetaEditor',
    path: '/__test/component/meta-editor',
    description:
      'Typed key-value metadata rows: all seven value types, plus mismatched, tombstoned, ' +
      'unknown-account, untyped, keyless and rejected-key states.',
  },
  {
    title: 'NewTransaction',
    path: '/__test/component/new-transaction',
    description: 'The new-transaction dialog: blank, seeded, loading, refused and failed.',
  },
  {
    title: 'ReportChart',
    path: '/__test/component/report-chart',
    description:
      'The charts of a report: each kind, one point, negative values, long axes and nothing to plot.',
  },
  {
    title: 'ReportNote',
    path: '/__test/component/report-note',
    description: 'A line of text from a report, in each tone.',
  },
  {
    title: 'ReportParams',
    path: '/__test/component/report-params',
    description:
      'The parameters of a report: every kind, unset, defaults, required, unknown values and bad ranges.',
  },
  {
    title: 'ReportSection',
    path: '/__test/component/report-section',
    description: 'A run of report blocks: untitled, unfolded and folded.',
  },
  {
    title: 'ReportSeries',
    path: '/__test/component/report-series',
    description: 'The chart series colours as swatches, touching segments and lines.',
  },
  {
    title: 'ReportStats',
    path: '/__test/component/report-stats',
    description: 'The headline figures of a report, in each tone and for an unpaid statement.',
  },
  {
    title: 'ReportTable',
    path: '/__test/component/report-table',
    description:
      'A table in a report: the example statement, each tone, every kind of cell and eight columns.',
  },
  {
    title: 'ReportTransactions',
    path: '/__test/component/report-transactions',
    description:
      'The transactions of a report by group: open, closed, empty and shared, with an editor open.',
  },
  {
    title: 'Sparkline',
    path: '/__test/component/sparkline',
    description: 'SVG cash-flow sparkline: inflow vs outflow over time.',
  },
  {
    title: 'StatCard',
    path: '/__test/component/stat-card',
    description: 'KPI tile: label, value, optional sub-line, tone variants.',
  },
  {
    title: 'Num',
    path: '/__test/component/num',
    description: 'Monetary amount display: positive, negative, zero, edge values.',
  },
  {
    title: 'BalanceCell',
    path: '/__test/component/balance-cell',
    description: 'Running balance over an in-cell bar: straddling, one-sided, degenerate, mixed.',
  },
  {
    title: 'PeriodNav',
    path: '/__test/component/period-nav',
    description: 'Shared period stepper: prev/next window nav + granularity select.',
  },
  {
    title: 'StatusPill',
    path: '/__test/component/status-pill',
    description: 'Semantic status badge: Good, Warn, Bad, Muted tones.',
  },
  {
    title: 'TagFilterSelect',
    path: '/__test/component/tag-filter-select',
    description: 'A select of one tag: none, chosen, unknown, required and disabled.',
  },
  {
    title: 'TagPicker',
    path: '/__test/component/tag-picker',
    description: 'Multi-select tag input with autocomplete and inline creation.',
  },
  {
    title: 'TagToken',
    path: '/__test/component/tag-token',
    description: 'Inline tag badge across all syntax-colour tones.',
  },
  {
    title: 'Toast',
    path: '/__test/component/toast',
    description: 'Top-layer transient notifications with optional actions.',
  },
  {
    title: 'TransactionDetail',
    path: '/__test/component/transaction-detail',
    description:
      'The transaction editor: costs, prices, spreads, inferred legs, unsaved drafts, deletes and reversals.',
  },
  {
    title: 'TransactionRow',
    path: '/__test/component/transaction-row',
    description:
      'Collapsed rows across glyphs, tags, splits, commodities and prices; one open, and a reversal.',
  },
];
</script>

<CardIndex heading="components" cards={CARDS} />
