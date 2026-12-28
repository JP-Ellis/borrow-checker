import { expect, test } from 'vitest';
import type { Amount, DecimalString } from '#lib/api/generated/contract.ts';
import { type RowFigure, rowFigure } from './figure.ts';

const amount = (value: string, currency_code: string): Amount => ({
  value: value as DecimalString,
  currency_code,
});
const OWN = amount('10.00', 'AUD');
const ZERO = amount('0.00', 'AUD');
const TOTAL = amount('50.00', 'AUD');
const MIXED = [TOTAL, amount('2.00', 'USD'), amount('3.00', 'EUR')];

const figure = (amount: Amount | null, extra = 0, archived = false) => ({
  amount,
  extra,
  archived,
});

test.each<[string, Amount | null, boolean, Amount[], string[], boolean, RowFigure]>([
  ['own balance', OWN, true, [], [], false, figure(OWN)],
  ['own balance beside a roll-up', OWN, true, MIXED, ['AUD'], false, figure(OWN)],
  ['no own postings', ZERO, false, [TOTAL], [], false, figure(null)],
  ['roll-up of several commodities', OWN, true, MIXED, [], true, figure(TOTAL, 2)],
  ['archived money in the one shown', OWN, true, MIXED, ['AUD'], true, figure(TOTAL, 2, true)],
  ['archived money in another', OWN, true, MIXED, ['USD'], true, figure(TOTAL, 2)],
  ['roll-up of one commodity', null, false, [TOTAL], [], true, figure(TOTAL)],
  ['roll-up that nets to zero', null, false, [ZERO], [], true, figure(ZERO)],
  ['empty roll-up', OWN, true, [], [], true, figure(null)],
])('%s', (_, balance, has_postings, rollup, rollup_archived, include, expected) => {
  const node = { balance, has_postings, rollup, rollup_archived };
  expect(rowFigure(node, include)).toEqual(expected);
});
