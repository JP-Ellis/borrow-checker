<script lang="ts">
import type { ComponentProps } from 'svelte';
import AccountHeader from '#lib/accounts/AccountHeader.svelte';
import DashboardView from '#lib/accounts/DashboardView.svelte';
import type { AccountDetail, AccountStats } from '#lib/api/generated/contract.ts';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { amount, assetNode, detailOf } from '#lib/testing/accounts.ts';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import Specimen from '../../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });
provideCatalog({ snapshot: null, failed: false, refresh: () => {} });
provideWriteEpoch(new WriteEpoch());
provideToasts(new ToastStore());

const ACCESS = assetNode('Smart Access', {
  mask: '4421',
  tags: [
    { id: 't-institution', path: 'institution:commbank' },
    { id: 't-type', path: 'type:transactional' },
  ],
});
const AMEX = assetNode('Amex Platinum', {
  account_type: 'Liability',
  mask: '9001',
  tags: [{ id: 't-credit', path: 'type:credit' }],
});
const PLAIN = assetNode('Examplebank');
const GROUP = assetNode('Examplebank', { has_sub_accounts: true });

const loaded = (fields: Partial<AccountDetail> = {}) => ({
  value: detailOf(ACCESS, { opened_on: '2024-07-01', ...fields }),
  failed: false,
  outdated: false,
});

const HEADERS: readonly [
  caption: string,
  detail: ComponentProps<typeof AccountHeader>['detail'],
][] = [
  ['header — loading', { value: undefined, failed: false, outdated: true }],
  ['header — open, with metadata', loaded()],
  ['header — closed (reopen)', loaded({ closed_on: '2026-06-30' })],
  ['header — archived (unarchive)', loaded({ closed_on: '2026-06-30', archived: true })],
  ['header — archived, never closed', loaded({ archived: true })],
  ['header — details unavailable', { value: undefined, failed: true, outdated: false }],
];

const STATS: AccountStats = {
  inflow: amount('1200.00'),
  outflow: amount('435.00'),
  internal: amount('250.00'),
  net: amount('765.00'),
  opening_balance: amount('3453.42'),
  closing_balance: amount('4218.42'),
  tx_count: 12,
  real_opening: null,
  real_closing: null,
  first_activity: null,
  includes_archived: false,
};
const FILTERED: AccountStats = {
  ...STATS,
  net: amount('-435.00'),
  closing_balance: amount('-2440.00'),
  internal: amount('0'),
  real_closing: amount('4218.42'),
};

const CHART = {
  title: 'Cash Flow (Last 3 Months)',
  points: [
    {
      label: "apr '26",
      inflow: amount('900.00'),
      outflow: amount('680.00'),
      includes_archived: false,
    },
    {
      label: 'may',
      inflow: amount('1200.00'),
      outflow: amount('435.00'),
      includes_archived: false,
    },
    {
      label: 'jun',
      inflow: amount('1050.00'),
      outflow: amount('710.00'),
      includes_archived: false,
    },
  ],
  error: undefined,
  busy: false,
};
const REFUSED = 'The filter didn’t run: unclosed ‘(’ (at “(”).';

const include = $state({ on: true });
const DASHBOARDS: readonly [
  caption: string,
  view: Omit<ComponentProps<typeof DashboardView>, 'include'>,
][] = [
  [
    'asset account with mask and tags',
    {
      node: ACCESS,
      range: 'June 2026',
      stats: { value: STATS, error: undefined, busy: false },
      chart: CHART,
      detail: loaded(),
    },
  ],
  [
    'liability — negative balance, filtered (muted real balance)',
    {
      node: AMEX,
      range: 'June 2026',
      stats: { value: FILTERED, error: undefined, busy: false },
      chart: { ...CHART, title: 'Cash Flow (Last 3 Months, filtered)' },
      detail: { value: detailOf(AMEX), failed: false, outdated: false },
    },
  ],
  [
    'sub-accounts, archived ones included',
    {
      node: GROUP,
      range: 'June 2026',
      stats: { value: { ...STATS, includes_archived: true }, error: undefined, busy: false },
      chart: { ...CHART, title: 'Cash Flow (Last 3 Months, filtered, includes archived)' },
      detail: { value: detailOf(GROUP), failed: false, outdated: false },
    },
  ],
  [
    'sub-accounts, first load',
    {
      node: GROUP,
      range: 'all time',
      stats: { value: undefined, error: undefined, busy: true },
      chart: { title: 'Cash Flow', points: [], error: undefined, busy: false },
      detail: { value: undefined, failed: false, outdated: true },
    },
  ],
  [
    'a filter the server refused',
    {
      node: PLAIN,
      range: 'all time',
      stats: { value: undefined, error: REFUSED, busy: false },
      chart: { ...CHART, error: REFUSED },
      detail: { value: detailOf(PLAIN), failed: false, outdated: false },
    },
  ],
];
</script>

<div class="showcase">
  {#each HEADERS as [caption, detail] (caption)}
    <Specimen {caption}><AccountHeader node={ACCESS} {detail} /></Specimen>
  {/each}
  {#each DASHBOARDS as [caption, view] (caption)}
    <Specimen {caption}><DashboardView {...view} {include} /></Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 48px;
  padding: 24px;
}
</style>
