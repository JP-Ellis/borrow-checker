<script lang="ts">
import { SvelteSet } from 'svelte/reactivity';
import Sidebar from '#lib/accounts/Sidebar.svelte';
import type {
  AccountNode,
  AccountType,
  Amount,
  DecimalString,
} from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { page } from '$app/state';

provideCurrencies({ list: [], refresh: () => {} });
provideFilter(
  new FilterStore(
    () => page.url,
    () => {},
    FALLBACK_PERIOD_DEFAULTS,
  ),
);

function amount(value: string, currency_code = 'AUD'): Amount {
  return { value: value as DecimalString, currency_code };
}

function account(
  name: string,
  account_type: AccountType,
  fields: Partial<AccountNode> = {},
): AccountNode {
  return {
    id: name.toLowerCase().replaceAll(' ', '-'),
    name,
    account_type,
    mask: null,
    balance: null,
    rollup: [],
    rollup_archived: [],
    has_sub_accounts: false,
    has_postings: false,
    parent_id: null,
    tags: [],
    opened_on: null,
    closed_on: null,
    ...fields,
  };
}

const SAMPLE = [
  account('Smart Access', 'Asset', { parent_id: 'bank', balance: amount('4218.42') }),
  account('Bank', 'Asset', {
    balance: amount('64210.00'),
    rollup: [amount('68428.42'), amount('1200.00', 'USD')],
  }),
  account('Amex Platinum', 'Liability', { balance: amount('-2440.00') }),
  account('Old Saver', 'Asset', { closed_on: '2026-06-30' }),
  account('Savings Pool', 'Asset', { rollup: [amount('150.00')], rollup_archived: ['AUD'] }),
  account('Joint Household Account', 'Asset', {
    closed_on: '2026-06-30',
    rollup: [amount('1250.00'), amount('5.00', 'USD')],
    rollup_archived: ['AUD'],
  }),
];

/** Each own balance matches its roll-up, so both panels read the same. */
function figure(name: string, type: AccountType, value: string, has_postings = true): AccountNode {
  const balance = amount(value);
  return account(name, type, { balance, has_postings, rollup: has_postings ? [balance] : [] });
}

const FIGURES = [
  figure('Petty Cash', 'Asset', '685.32'),
  figure('Term Deposit', 'Asset', '43210.00'),
  figure('Coin Jar', 'Asset', '0.42'),
  figure('Clearing', 'Asset', '0.00'),
  figure('Unused Saver', 'Asset', '0.00', false),
  figure('Home Loan', 'Liability', '-1250000.00'),
];

interface Panel {
  label: string;
  caption: string;
  nodes: AccountNode[];
  selectedId: string | undefined;
  collapsed: boolean;
  includeDescendants: boolean;
  expanded: SvelteSet<string>;
}

const PANELS: readonly Panel[] = [
  {
    label: 'expanded',
    caption: 'expanded — full tree',
    nodes: SAMPLE,
    selectedId: 'smart-access',
    collapsed: false,
    includeDescendants: true,
    expanded: new SvelteSet(),
  },
  {
    label: 'collapsed',
    caption: 'collapsed — dot rail',
    nodes: SAMPLE,
    selectedId: 'smart-access',
    collapsed: true,
    includeDescendants: true,
    expanded: new SvelteSet(),
  },
  {
    label: 'figures, sub-accounts on',
    caption: 'figures — sub-accounts on',
    nodes: FIGURES,
    selectedId: undefined,
    collapsed: false,
    includeDescendants: true,
    expanded: new SvelteSet(),
  },
  {
    label: 'figures, sub-accounts off',
    caption: 'figures — sub-accounts off',
    nodes: FIGURES,
    selectedId: undefined,
    collapsed: false,
    includeDescendants: false,
    expanded: new SvelteSet(),
  },
];
</script>

<div class="showcase">
  {#each PANELS as { label, caption, ...sidebar } (label)}
    <section aria-label={label}>
      <p>{caption}</p>
      <div class={['frame', sidebar.collapsed && 'narrow']}>
        <Sidebar {...sidebar} />
      </div>
    </section>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-wrap: wrap;
  gap: 32px;
  padding: 24px;
}

p {
  font-size: 11px;
  color: var(--bc-ink-mute);
  margin-bottom: 8px;
}

.frame {
  width: 200px;
  border: 1px solid var(--bc-border);
}

.narrow { width: 48px; }
</style>
