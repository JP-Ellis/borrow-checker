import { expect, test } from 'vitest';
import type { AccountNode } from '#lib/api/generated/contract.ts';
import { accountPaths, filterAccounts, type Marked, markPath } from './account-path.ts';

function node(id: string, name: string, parent_id: string | null): AccountNode {
  return {
    id,
    name,
    parent_id,
    account_type: 'Asset',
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

test.each([
  ['a root has no prefix', [node('a', 'Assets', null)], ['Assets']],
  [
    'a chain is joined from its root, in the order given',
    [node('c', 'Checking', 'b'), node('a', 'Assets', null), node('b', 'Bank', 'a')],
    ['Assets :: Bank :: Checking', 'Assets', 'Assets :: Bank'],
  ],
  ['an orphan starts its own path', [node('c', 'CarLoan', 'missing')], ['CarLoan']],
  ['a cycle ends', [node('a', 'A', 'b'), node('b', 'B', 'a')], ['B :: A', 'A :: B']],
])('account paths: %s', (_, nodes, names) => {
  expect(accountPaths(nodes)).toEqual(nodes.map(({ id }, i) => ({ id, name: names[i] })));
});

test.each([
  ['', ['a1', 'a2', 'e1']],
  ['  ', ['a1', 'a2', 'e1']],
  ['savings', ['a2']],
  ['assets', ['a1', 'a2']],
  ['zzz', []],
])('the accounts matching %j', (query, ids) => {
  const accounts = [
    { id: 'a1', name: 'Assets :: Checking' },
    { id: 'a2', name: 'Assets :: Savings' },
    { id: 'e1', name: 'Expenses :: Groceries' },
  ];
  expect(filterAccounts(accounts, query).map(({ id }) => id)).toEqual(ids);
});

/** `|` is the cut between prefix and leaf, and brackets hold the hit. */
function written({ prefix, leaf }: { prefix: Marked; leaf: Marked }): string {
  const part = ({ before, hit, after }: Marked) =>
    `${before}${hit === '' ? '' : `[${hit}]`}${after}`;
  return `${part(prefix)}|${part(leaf)}`;
}

test.each([
  ['Expenses:Food:Groceries', 'gro', 'Expenses:Food:|[Gro]ceries'],
  ['Groceries', 'gro', '|[Gro]ceries'],
  ['Food:Gro', 'gro', 'Food:|[Gro]'],
  ['Assets:Cash', 'zzz', 'Assets:|Cash'],
  // `İ` lowercases to two characters.
  ['İstanbul', 'stan', '|İ[stan]bul'],
  ['İstanbul', 'i', '|[İ]stanbul'],
  ['Großmann', 'mann', '|Groß[mann]'],
  ['Café :: Lait', 'café', '[Café] :: |Lait'],
  ['Assets:Cash', '', 'Assets:|Cash'],
  ['Assets :: BankA :: Holiday', 'banka :: hol', 'Assets :: [BankA :: ]|[Hol]iday'],
  ['Assets :: Holiday', 'hol', 'Assets :: |[Hol]iday'],
  ['Holiday', 'day', '|Holi[day]'],
  ['Assets :: Checking', '', 'Assets :: |Checking'],
  ['Cash', '', '|Cash'],
])('%s searched for %j reads %s', (path, query, expected) => {
  expect(written(markPath(path, query))).toBe(expected);
});
