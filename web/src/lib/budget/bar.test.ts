import { expect, test } from 'vitest';
import type { DecimalString } from '#lib/api/generated/contract.ts';
import { amount } from '#lib/testing/accounts.ts';
import { fill, paceAt, segments } from './bar.ts';

type Parts = [claimed: string, unallocated: string, unbudgeted: string];
type Widths = [claimed: number, unallocated: number, unbudgeted: number, overflows: boolean];

const parts = ([claimed, unallocated, unbudgeted]: Parts) => ({
  claimed: amount(claimed).value,
  unallocated: amount(unallocated).value,
  unbudgeted: amount(unbudgeted).value,
});

test.each<[string, string | null, Parts, Widths]>([
  ['an envelope stacks', '800', ['581', '31', '0'], [58, 3, 0, false]],
  ['an overrun stops at the end', '80', ['95', '0', '120'], [95, 0, 5, true]],
  ['an income target takes income', '-493.15', ['-222', '0', '0'], [36, 0, 0, false]],
  ['spending makes no progress on income', '-500', ['500', '0', '0'], [0, 0, 0, false]],
  ['a net refund makes none on a limit', '300', ['-50', '0', '0'], [0, 0, 0, false]],
  ['only the opposing part goes', '400', ['200', '-40', '40'], [40, 0, 8, false]],
  ['no target draws nothing', null, ['50', '0', '0'], [0, 0, 0, false]],
  ['a zero target draws nothing', '0.00', ['50', '0', '0'], [0, 0, 0, false]],
])('%s', (_, target, amounts, [claimed, unallocated, unbudgeted, overflows]) => {
  const node = { actual: null, ...parts(amounts) };
  expect(segments(node, target === null ? null : amount(target))).toEqual({
    claimed,
    unallocated,
    unbudgeted,
    overflows,
  });
});

test.each<[string, [value: string, code: string][] | null, boolean]>([
  ['no actual', null, true],
  ['the same currency', [['300', 'AUD']], true],
  ['another currency', [['300', 'USD']], false],
  [
    'several currencies',
    [
      ['300', 'AUD'],
      ['123', 'USD'],
    ],
    false,
  ],
])('against AUD, %s draws a bar: %s', (_, actual, draws) => {
  const node = {
    actual: actual?.map(([value, code]) => amount(value, code)) ?? null,
    ...parts(['300', '0', '0']),
  };
  expect(segments(node, amount('500')).claimed > 0).toBe(draws);
});

test.each<[string | null, number | null]>([
  [null, null],
  ['0', 0],
  ['0.5', 40],
  ['1', null],
])('with %s of the window gone, today is at %s', (elapsed, at) => {
  expect(paceAt(elapsed as DecimalString | null)).toBe(at);
});

test.each<[spent: string | null, target: string | null, percent: number]>([
  ['50', '200', 25],
  ['300', '200', 100],
  ['-50', '200', 0],
  ['-50', '-200', 25],
  ['50', '0', 0],
  ['50', null, 0],
  [null, '200', 0],
])('%s of %s fills %s%%', (spent, target, percent) => {
  expect(
    fill({
      spent: spent === null ? null : amount(spent),
      effective_target: target === null ? null : amount(target),
    }),
  ).toBe(percent);
});
