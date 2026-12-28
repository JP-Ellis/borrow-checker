import { describe, expect, it, test } from 'vitest';
import type { AccountDetail, AccountType } from '#lib/api/generated/contract.ts';
import { assetNode, detailOf } from '#lib/testing/accounts.ts';
import { newParents, parentChoices, stateOf, treeOrder } from './tree-order.ts';

/** An account whose id is its name in lower case. */
function account(name: string, parent_id: string | null, fields: Partial<AccountDetail> = {}) {
  return detailOf(assetNode(name), { parent_id, ...fields });
}

const typed = (account_type: AccountType) => ({ account_type });

const TREE = [
  account('Food', 'expenses', typed('Expense')),
  account('Savings', 'bank'),
  account('Expenses', null, typed('Expense')),
  account('Cards', null, typed('Liability')),
  account('Bank', 'assets', { archived: false }),
  account('Assets', null),
  account('Cheque', 'bank'),
];
const OLD = account('Old', 'assets', { closed_on: '2025-06-30' });
const GONE = account('Gone', 'assets', { archived: true });
const PLACES = [...TREE, OLD, GONE];

const ids = (accounts: AccountDetail[]) => accounts.map(({ id }) => id).join(' ');

describe('the tree order', () => {
  test.each<[string, AccountDetail[], string]>([
    [
      'goes by type, then name, each with those below it',
      TREE,
      '0 assets, 1 bank, 2 cheque, 2 savings, 0 cards, 0 expenses, 1 food',
    ],
    [
      'puts an orphan at the top and leaves a cycle out',
      [account('Lost', 'missing'), account('A', 'b'), account('B', 'a')],
      '0 lost',
    ],
    ['of nothing is empty', [], ''],
  ])('%s', (_, accounts, expected) => {
    const order = treeOrder(accounts).map((placed) => `${placed.depth} ${placed.account.id}`);
    expect(order.join(', ')).toBe(expected);
  });
});

it.each([
  [false, null, 'active'],
  [false, '2025-06-30', 'closed'],
  [true, null, 'archived'],
  [true, '2025-06-30', 'archived'],
])('archived %s and closed on %s reads as %s', (archived, closed_on, expected) => {
  expect(stateOf({ archived, closed_on })).toBe(expected);
});

describe('a saved account can move under', () => {
  const done = { closed_on: '2025-06-30', archived: true };
  test.each<[string, AccountDetail, (string | null)[], string]>([
    ['nothing in its own subtree', account('Bank', 'assets', done), [], 'assets gone old'],
    ['its own type alone', account('Food', 'expenses', typed('Expense')), [], 'expenses'],
    [
      'no closed account while open',
      account('Cheque', 'bank', { archived: true }),
      [],
      'assets bank savings gone',
    ],
    [
      'no archived account while active',
      account('Cheque', 'bank', { closed_on: '2025-06-30' }),
      [],
      'assets bank savings old',
    ],
    [
      'a closed parent it already has',
      account('Cheque', 'old'),
      ['old'],
      'assets bank savings old',
    ],
    [
      'an archived parent it already has',
      account('Cheque', 'gone'),
      ['gone'],
      'assets bank savings gone',
    ],
  ])('%s', (_, moved, keep, expected) => {
    expect(ids(parentChoices(PLACES, moved, keep))).toBe(expected);
  });
});

test.each<[AccountType | null, string | null, string]>([
  ['Asset', null, 'assets bank cheque savings'],
  [null, null, 'assets bank cheque savings cards expenses food'],
  ['Liability', 'old', 'old cards'],
])('a new account of type %s, now under %s, can go under %s', (type, keep, expected) => {
  expect(ids(newParents(PLACES, type, keep))).toBe(expected);
});
