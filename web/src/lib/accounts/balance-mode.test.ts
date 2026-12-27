import { expect, test } from 'vitest';
import type { Amount, DecimalString, RegisterRow } from '#lib/api/generated/contract.ts';
import { registerRow } from '#lib/testing/register.ts';
import {
  type BalanceMode,
  balanceAxes,
  balanceOf,
  modeLabel,
  nextMode,
  parseMode,
} from './balance-mode.ts';

test.each<[BalanceMode, BalanceMode]>([
  ['real', 'sum'],
  ['sum', 'off'],
  ['off', 'real'],
])('%s turns to %s, which a reload keeps', (from, to) => {
  expect(nextMode(from)).toBe(to);
  expect(parseMode(to)).toBe(to);
});

test.each([null, 'garbage'])('a stored %s reads as real', (stored) => {
  expect(parseMode(stored)).toBe('real');
});

test.each<[BalanceMode, boolean, string]>([
  ['real', true, 'balance: real'],
  ['sum', true, 'balance: filtered sum'],
  ['sum', false, 'balance: sum'],
  ['off', true, 'balance: off'],
])('the label of %s, filtered %s', (mode, filtered, expected) => {
  expect(modeLabel(mode, filtered)).toBe(expected);
});

const amount = (value: string, currency_code: string): Amount => ({
  value: value as DecimalString,
  currency_code,
});

function row(
  id: string,
  balance_after: Amount | null,
  filtered_sum_after: Amount | null,
): RegisterRow {
  return registerRow({ id }, { balance_after, filtered_sum_after });
}

const ROWS = [
  row('a', amount('-120.00', 'AUD'), amount('5.00', 'AUD')),
  row('b', amount('80.00', 'AUD'), amount('9.00', 'AUD')),
  row('c', amount('10.00', 'XYZ'), null),
  row('d', null, null),
];

test.each<[BalanceMode, [string, [string, string]][]]>([
  [
    'real',
    [
      ['AUD', ['-120.00', '80.00']],
      ['XYZ', ['0', '10.00']],
    ],
  ],
  ['sum', [['AUD', ['0', '9.00']]]],
  ['off', []],
])('the axes of %s are per commodity and hold zero', (mode, expected) => {
  expect([...balanceAxes(ROWS, mode)]).toEqual(expected);
});

test('a row over several commodities has no balance', () => {
  expect(ROWS.map((each) => balanceOf(each, 'real')?.value)).toEqual([
    '-120.00',
    '80.00',
    '10.00',
    undefined,
  ]);
});
