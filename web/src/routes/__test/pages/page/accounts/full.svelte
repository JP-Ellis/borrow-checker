<script lang="ts">
import { SvelteSet } from 'svelte/reactivity';
import AccountBar from '#lib/accounts/AccountBar.svelte';
import DashboardView from '#lib/accounts/DashboardView.svelte';
import Register from '#lib/accounts/Register.svelte';
import Sidebar from '#lib/accounts/Sidebar.svelte';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { provideTransactionLink, TransactionLink } from '#lib/stores/transaction-link.ts';
import { amount, assetNode, detailOf, statsOf } from '#lib/testing/accounts.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import { leg, payee, registerRow } from '#lib/testing/register.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import { page } from '$app/state';

provideEditing();
provideSettings(settingsStore(SETTINGS));
const filter = provideFilter(
  new FilterStore(
    () => page.url,
    () => {},
    FALLBACK_PERIOD_DEFAULTS,
  ),
);
provideTransactionLink(new TransactionLink(filter));

const CHECKING = assetNode('Checking', { balance: amount('4075.80'), mask: '4421' });
const NODES = [
  CHECKING,
  assetNode('Savings', { balance: amount('12500.00') }),
  assetNode('Credit Card', { account_type: 'Liability', balance: amount('-640.00') }),
  assetNode('Salary', { account_type: 'Income', balance: amount('-4280.00') }),
  assetNode('Groceries', { account_type: 'Expense', balance: amount('84.20') }),
];

const ROWS = [
  registerRow(
    {
      id: 'salary',
      metadata: payee('Generic Employer'),
      postings: [leg('salary', '-4280.00'), leg(CHECKING.id, '4280.00')],
    },
    { headline: [amount('4280.00')], balance_after: amount('4075.80') },
  ),
  registerRow(
    {
      id: 'grocer',
      date: '2026-04-28',
      metadata: payee('Generic Grocer'),
      postings: [leg(CHECKING.id, '-84.20'), leg('groceries', '84.20')],
    },
    { headline: [amount('-84.20')], balance_after: amount('-204.20') },
  ),
];

const stats = { value: statsOf('4075.80'), error: undefined, busy: false };
const chart = {
  title: 'Cash Flow (Last 2 Months)',
  points: [
    { label: "mar '26", inflow: amount('900'), outflow: amount('680'), includes_archived: false },
    { label: 'apr', inflow: amount('4280'), outflow: amount('84.20'), includes_archived: false },
  ],
  error: undefined,
  busy: false,
};
const include = $state({ on: false });
const expanded = new SvelteSet<string>();
let register: Register;
</script>

<div class="accounts">
  <div class="sidebar">
    <Sidebar
      nodes={NODES}
      selectedId={CHECKING.id}
      collapsed={false}
      {expanded}
      includeDescendants={include.on}
    />
  </div>
  <div class="main">
    <AccountBar path="Assets :: Checking" {stats} onadd={() => register.openDraft()} />
    <DashboardView
      node={CHECKING}
      range="all time"
      {stats}
      {chart}
      detail={{ value: detailOf(CHECKING), failed: false, outdated: false }}
      {include}
    />
    <Register
      bind:this={register}
      register={{
        rows: ROWS,
        current: true,
        accounts: [CHECKING.id],
        includesArchived: false,
        total: ROWS.length,
        more: false,
        busy: false,
        error: undefined,
        extend: () => {},
      }}
      failure={undefined}
      node={CHECKING}
      nodes={NODES}
      latest={{ run: () => {}, busy: false }}
      scroller={document.body}
    />
  </div>
</div>

<style lang="scss">
@use 'tokens/breakpoints' as bp;

.accounts { display: flex; }

.sidebar {
  width: var(--bc-sidebar-width);
  flex-shrink: 0;
  border-right: 1px solid var(--bc-border);
  background: var(--bc-surface);
}

.main {
  flex: 1;
  min-width: 0;
  container: accounts-main / inline-size;
}

@media (max-width: #{bp.$bp-md - 1px}) {
  .sidebar { width: var(--bc-sidebar-collapsed-width); }
}
</style>
