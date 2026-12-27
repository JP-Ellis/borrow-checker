import { expect, test } from 'vitest';
import { categoryLabel } from './category.ts';

test.each([
  ['no counterpart', [], '—'],
  ['one, as it is', ['Expenses :: Groceries'], 'Expenses :: Groceries'],
  [
    'siblings',
    ['Expenses :: Groceries', 'Expenses :: Alcohol', 'Expenses :: Snacks'],
    'Expenses :: {Groceries, Alcohol, Snacks}',
  ],
  [
    'deep siblings',
    ['Expenses :: Food :: Groceries', 'Expenses :: Food :: Snacks'],
    'Expenses :: Food :: {Groceries, Snacks}',
  ],
  [
    'mixed depths',
    ['Expenses :: Food :: Groceries', 'Expenses :: Healthcare'],
    'Expenses :: {Food :: Groceries, Healthcare}',
  ],
  [
    'nested branches',
    [
      'Expenses :: Utilities :: Electricity :: Usage',
      'Expenses :: Utilities :: Electricity :: Connection',
      'Expenses :: Utilities :: Gas :: Usage',
      'Expenses :: Utilities :: Gas :: Connection',
    ],
    'Expenses :: Utilities :: {Electricity :: {Usage, Connection}, Gas :: {Usage, Connection}}',
  ],
  ['two roots', ['Expenses :: Groceries', 'Income :: Interest'], 'split transaction'],
  [
    'two roots, one shared by two',
    ['Expenses :: Groceries', 'Expenses :: Healthcare', 'Income :: Interest'],
    'split transaction',
  ],
  [
    'one account twice',
    ['Expenses :: Groceries', 'Expenses :: Groceries'],
    'Expenses :: Groceries',
  ],
  [
    'an account and one inside it',
    ['Expenses :: Food', 'Expenses :: Food :: Groceries'],
    'Expenses :: {Food, Food :: Groceries}',
  ],
  [
    'an account and one inside it, beside another',
    ['Expenses :: Health', 'Expenses :: Food', 'Expenses :: Food :: Groceries'],
    'Expenses :: {Health, Food, Food :: Groceries}',
  ],
  ['a root and one inside it', ['Expenses', 'Expenses :: Food'], 'split transaction'],
])('categoryLabel: %s', (_, accounts, expected) => {
  expect(categoryLabel(accounts)).toBe(expected);
});
