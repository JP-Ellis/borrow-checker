<script lang="ts">
import { type ComponentProps, onMount } from 'svelte';
import Register from '#lib/accounts/Register.svelte';
import type { Amount, DecimalString } from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { provideTransactionLink, TransactionLink } from '#lib/stores/transaction-link.ts';
import { accountsOf, provideEditing } from '#lib/testing/editing.ts';
import { leg, payee, registerRow } from '#lib/testing/register.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import { page } from '$app/state';
import Specimen from '../../../Specimen.svelte';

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

const CHECKING = 'Assets :: Checking';
const aud = (value: string): Amount => ({ value: value as DecimalString, currency_code: 'AUD' });

const ROWS = [
  registerRow(
    {
      id: 'salary',
      metadata: payee('Generic Employer'),
      tags: [{ id: 'work', path: 'work' }],
      postings: [leg('Income :: Salary', '-4280.00'), leg(CHECKING, '4280.00')],
    },
    {
      headline: [aud('4280.00')],
      balance_after: aud('4075.80'),
      filtered_sum_after: aud('4195.80'),
    },
  ),
  registerRow(
    {
      id: 'grocer',
      date: '2026-04-28',
      metadata: payee('Generic Grocer'),
      postings: [leg(CHECKING, '-84.20'), leg('Expenses :: Groceries', '84.20')],
    },
    { headline: [aud('-84.20')], balance_after: aud('-204.20'), filtered_sum_after: aud('-84.20') },
  ),
];

const NODES = accountsOf(ROWS.map((row) => row.transaction));

type State = ComponentProps<typeof Register>['register'];

const LOADED: State = {
  rows: ROWS,
  current: true,
  accounts: [CHECKING],
  includesArchived: false,
  total: ROWS.length,
  more: false,
  busy: false,
  error: undefined,
  extend: () => {},
};
const DRAFTING = 'a new transaction above the rows';
const registers: Record<string, Register> = $state({});
onMount(() => registers[DRAFTING]?.openDraft());

const REFUSED = "The filter didn’t run: unclosed '('";

const CASES: readonly [caption: string, register: State, failure?: string][] = [
  ['every row loaded (j, k, Enter and Escape work)', LOADED],
  [DRAFTING, LOADED],
  ['archived sub-accounts among the rows', { ...LOADED, includesArchived: true }],
  ['more rows to load', { ...LOADED, total: 250, more: true }],
  ['loading the next page', { ...LOADED, total: 250, more: true, busy: true }],
  ['no transactions', { ...LOADED, rows: [], total: 0 }],
  ['first load', { ...LOADED, rows: [], total: 0, current: false, busy: true }],
  ['first load failed', { ...LOADED, rows: [], total: 0, current: false }, REFUSED],
  ['a new filter failed over old rows', { ...LOADED, current: false }, REFUSED],
];
</script>

<div class="showcase">
  {#each CASES as [caption, register, failure] (caption)}
    <Specimen {caption}>
      <Register
        bind:this={registers[caption]}
        {register}
        {failure}
        node={{ id: CHECKING, name: CHECKING }}
        nodes={NODES}
        latest={{ run: () => {}, busy: false }}
        scroller={document.body}
      />
    </Specimen>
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
