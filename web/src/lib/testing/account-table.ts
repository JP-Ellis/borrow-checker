/** What the accounts table needs around it, for its QA pages. */
import type { AccountDetail } from '#lib/api/generated/contract.ts';
import { AccountDrafts } from '#lib/settings/accounts/account-drafts.svelte.ts';
import { assetNode, detailOf } from './accounts.ts';
import { COMMODITIES } from './editing.ts';

/** An open account that `path` names, with its id made of its last part. */
export function accountAt(path: string, fields: Partial<AccountDetail> = {}): AccountDetail {
  const name = path.split(' :: ').at(-1) ?? path;
  return detailOf(assetNode(name), { path, opened_on: '2024-01-01', ...fields });
}

export function draftsOf(accounts: AccountDetail[]): AccountDrafts {
  return new AccountDrafts(
    () => accounts,
    () => ({ currencies: COMMODITIES, display: 'AUD' }),
    { written: () => {}, failed: () => {}, warned: () => {} },
  );
}

export function loadOf(accounts: AccountDetail[]) {
  return { value: accounts, error: undefined, refetch: () => {} };
}

export const TAGS = {
  list: [
    { id: 't-joint', path: 'joint' },
    { id: 't-work', path: 'work' },
  ],
  add: () => {},
  error: undefined,
  refetch: () => {},
};
