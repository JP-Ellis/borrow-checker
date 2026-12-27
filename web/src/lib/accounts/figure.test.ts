import { expect, test } from 'vitest';
import type { Amount, DecimalString } from '#lib/api/generated/contract.ts';
import { rowFigure } from './figure.ts';

const amount = (value: string, currency_code: string): Amount => ({
  value: value as DecimalString,
  currency_code,
});
const OWN = amount('10.00', 'AUD');
const ZERO = amount('0.00', 'AUD');
const TOTAL = amount('50.00', 'AUD');
const MIXED = [TOTAL, amount('2.00', 'USD'), amount('3.00', 'EUR')];

test.each<[string, Amount | null, boolean, Amount[], boolean, Amount | null, number]>([
  ['own balance', OWN, true, [], false, OWN, 0],
  ['own balance beside a roll-up', OWN, true, MIXED, false, OWN, 0],
  ['no own postings', ZERO, false, [TOTAL], false, null, 0],
  ['roll-up of several commodities', OWN, true, MIXED, true, TOTAL, 2],
  ['roll-up of one commodity', null, false, [TOTAL], true, TOTAL, 0],
  ['roll-up that nets to zero', null, false, [ZERO], true, ZERO, 0],
  ['empty roll-up', OWN, true, [], true, null, 0],
])('%s', (_, balance, has_postings, rollup, includeDescendants, expected, extra) => {
  expect(rowFigure({ balance, has_postings, rollup }, includeDescendants)).toEqual({
    amount: expected,
    extra,
  });
});
