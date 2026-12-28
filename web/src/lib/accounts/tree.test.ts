import { expect, test } from 'vitest';
import type { AccountNode, AccountType } from '#lib/api/generated/contract.ts';
import { accountTree, ancestorsOf, descendantsOf, flatten } from './tree.ts';

function node(name: string, account_type: AccountType, parent_id: string | null): AccountNode {
  return {
    id: name.toLowerCase(),
    name,
    account_type,
    parent_id,
    mask: null,
    balance: null,
    rollup: [],
    rollup_archived: [],
    has_sub_accounts: false,
    has_postings: false,
    tags: [],
    opened_on: null,
    closed_on: null,
  };
}

const NODES = [
  node('Expenses', 'Expense', null),
  node('Food', 'Expense', 'expenses'),
  node('Wallet', 'Asset', null),
  node('Assets', 'Asset', null),
  node('Bank', 'Asset', 'assets'),
  node('Savings', 'Asset', 'bank'),
  node('Cheque', 'Asset', 'bank'),
  node('Orphan', 'Asset', 'gone'),
];

test('the tree runs by type then name, each account under its parent', () => {
  expect(flatten(accountTree(NODES)).map(({ path }) => path)).toEqual([
    'Assets',
    'Assets :: Bank',
    'Assets :: Bank :: Cheque',
    'Assets :: Bank :: Savings',
    'Wallet',
    'Expenses',
    'Expenses :: Food',
  ]);
});

const CYCLE = [node('A', 'Asset', 'b'), node('B', 'Asset', 'a')];

test.each([
  ['nearest first', NODES, 'savings', ['bank', 'assets']],
  ['none for a root', NODES, 'assets', []],
  ['none for an unknown id', NODES, 'missing', []],
  ['once each in a cycle', CYCLE, 'a', ['b']],
])('ancestors: %s', (_, nodes, id, expected) => {
  expect(ancestorsOf(nodes, id)).toEqual(expected);
});

test.each([
  ['at every depth', NODES, 'assets', ['bank', 'savings', 'cheque']],
  ['none for a leaf', NODES, 'savings', []],
  ['once each in a cycle', CYCLE, 'a', ['b']],
])('descendants: %s', (_, nodes, id, expected) => {
  expect(descendantsOf(nodes, id)).toEqual(expected);
});
