<script lang="ts">
import { ApiError } from '#lib/api/generated/contract.ts';
import Accounts from '#lib/settings/accounts/Accounts.svelte';
import { accountAt, draftsOf, loadOf, TAGS } from '#lib/testing/account-table.ts';
import { amount } from '#lib/testing/accounts.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import Specimen from '../../../Specimen.svelte';

provideEditing();

const EXPENSE = { account_type: 'Expense', commodity_codes: [] } as const;
const LIST = [
  accountAt('Assets', { commodity_codes: [] }),
  accountAt('Assets :: Bank', { parent_id: 'assets', commodity_codes: [] }),
  accountAt('Assets :: Bank :: Cheque', { parent_id: 'bank' }),
  accountAt('Assets :: Bank :: Legacy', {
    parent_id: 'bank',
    commodity_codes: ['USD', 'AUD'],
    closed_on: '2023-12-31',
    archived: true,
  }),
  accountAt('Assets :: Bank :: Old', { parent_id: 'bank', closed_on: '2025-06-30' }),
  accountAt('Assets :: Car', {
    parent_id: 'assets',
    tags: [{ id: 't-joint', path: 'joint' }],
    acquisition: {
      date: '2024-03-01',
      cost: amount('12000').value,
      depreciation_policy: { type: 'straight_line', annual_rate: amount('0.20').value },
    },
  }),
  accountAt('Expenses', { ...EXPENSE, commodity_codes: [] }),
  accountAt('Expenses :: Food', { ...EXPENSE, commodity_codes: [], parent_id: 'expenses' }),
];
const FAILURE = new ApiError({ kind: 'internal', detail: 'database is locked' });
const refetch = () => {};
</script>

<div class="page">
  <Specimen caption="every kind of account">
    <Accounts accounts={loadOf(LIST)} drafts={draftsOf(LIST)} tags={TAGS} />
  </Specimen>
  <Specimen caption="loading">
    <Accounts
      accounts={{ value: undefined, error: undefined, refetch }}
      drafts={draftsOf([])}
      tags={TAGS}
    />
  </Specimen>
  <Specimen caption="failed">
    <Accounts
      accounts={{ value: undefined, error: FAILURE, refetch }}
      drafts={draftsOf([])}
      tags={TAGS}
    />
  </Specimen>
  <Specimen caption="empty, after a reload and a tag load that failed">
    <Accounts
      accounts={{ value: [], error: FAILURE, refetch }}
      drafts={draftsOf([])}
      tags={{ ...TAGS, error: FAILURE }}
    />
  </Specimen>
</div>
