/** The order of the account rows, and where in the tree an account may move. */

import { byName, byTypeThenName } from '#lib/accounts/tree.ts';
import type { AccountDetail, AccountType } from '#lib/api/generated/contract.ts';

export interface PlacedAccount {
  /** 0 at the top level. */
  depth: number;
  account: AccountDetail;
}

/**
 * The accounts as the sidebar orders them, each followed by those below it. One
 * whose parent is not listed counts as top level. One that only a parent cycle
 * leads to is left out.
 */
export function treeOrder(accounts: readonly AccountDetail[]): PlacedAccount[] {
  const known = new Set(accounts.map(({ id }) => id));
  const byParent = Map.groupBy(accounts, ({ parent_id }) =>
    parent_id !== null && known.has(parent_id) ? parent_id : null,
  );
  const placed = (level: readonly AccountDetail[], depth: number): PlacedAccount[] =>
    level.flatMap((account) => [
      { depth, account },
      ...placed((byParent.get(account.id) ?? []).toSorted(byName), depth + 1),
    ]);
  return placed((byParent.get(null) ?? []).toSorted(byTypeThenName), 0);
}

/** The account's lifecycle state. An archived account can be closed too. */
export function stateOf({
  archived,
  closed_on,
}: Pick<AccountDetail, 'archived' | 'closed_on'>): 'active' | 'closed' | 'archived' {
  if (archived) return 'archived';
  return closed_on === null ? 'active' : 'closed';
}

/**
 * The accounts that `account` may sit under, in tree order: those of its type,
 * outside its own subtree. A closed parent needs a closed account, and an
 * archived one an archived account. Any account in `keep` is offered as well,
 * so the picker can show a choice that is no longer valid.
 */
export function parentChoices(
  accounts: readonly AccountDetail[],
  account: AccountDetail,
  keep: readonly (string | null)[],
): AccountDetail[] {
  const children = Map.groupBy(accounts, ({ parent_id }) => parent_id);
  // A `Set` also visits what is added while it is walked.
  const subtree = new Set([account.id]);
  for (const id of subtree) {
    for (const child of children.get(id) ?? []) subtree.add(child.id);
  }
  return treeOrder(accounts)
    .map((placed) => placed.account)
    .filter(
      (parent) =>
        keep.includes(parent.id) ||
        (parent.account_type === account.account_type &&
          !subtree.has(parent.id) &&
          (parent.closed_on === null || account.closed_on !== null) &&
          (!parent.archived || account.archived)),
    );
}

/**
 * The accounts a new one may sit under, in tree order: the open, active ones of
 * `type`, or of every type while it is `null`. `keep` is offered as well.
 */
export function newParents(
  accounts: readonly AccountDetail[],
  type: AccountType | null,
  keep: string | null = null,
): AccountDetail[] {
  return treeOrder(accounts)
    .map(({ account }) => account)
    .filter(
      (parent) =>
        parent.id === keep ||
        ((type === null || parent.account_type === type) && stateOf(parent) === 'active'),
    );
}
