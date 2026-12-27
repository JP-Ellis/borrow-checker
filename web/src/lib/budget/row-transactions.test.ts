import { describe, expect, test } from 'vitest';
import type { PostingAmount } from '#lib/api/generated/contract.ts';
import { amount } from '#lib/testing/accounts.ts';
import { countedRow } from '#lib/testing/budget.ts';
import { leg } from '#lib/testing/register.ts';
import { sharedYear, spreadNote } from './row-transactions.ts';

test.each([
  ['in the window’s year', ['2026-01-01', '2026-12-31'], '2026'],
  ['none', [], '2026'],
  ['one from the year before', ['2026-01-01', '2025-12-31'], null],
])('the year of rows %s', (_, dates, year) => {
  const rows = dates.map((date) => countedRow({ id: date, date }, []));
  expect(sharedYear(rows, '2026-06-01')).toBe(year);
});

describe('the note of a spread bill', () => {
  /** An A$1,200 bill over `spread` and its bank leg. */
  const bill = (from: string | null, until: string | null, stated?: PostingAmount) => {
    const posting = {
      ...leg('Expenses :: Insurance', '1200.00'),
      id: 'bill',
      spread_from: from,
      spread_until: until,
    };
    const postings = [
      stated === undefined ? posting : { ...posting, amount: stated },
      { ...leg('Assets :: Checking', '-1200.00'), id: 'bank' },
    ];
    return { id: 'tx', postings };
  };

  test.each([
    ['inside the year', '2026-01-01', '2026-12-31', '1 Jan–31 Dec'],
    ['across years', '2025-12-01', '2026-11-30', '1 Dec 2025–30 Nov 2026'],
    ['of one day', '2026-09-05', '2026-09-05', '5 Sep–5 Sep'],
  ])('%s', (_, from, until, range) => {
    const row = countedRow(bill(from, until), ['bill']);
    expect(spreadNote(row, '2026')).toEqual({ amount: amount('1200.00'), range });
  });

  test.each<[string, string | null, string | null, PostingAmount | undefined, string[]]>([
    ['unspread', null, null, undefined, ['bill']],
    ['one-ended', '2026-01-01', null, undefined, ['bill']],
    ['inverted', '2026-12-31', '2026-01-01', undefined, ['bill']],
    ['of two counted postings', '2026-01-01', '2026-12-31', undefined, ['bill', 'bank']],
    ['of no single amount', '2026-01-01', '2026-12-31', 'Ambiguous', ['bill']],
    [
      'of two commodities',
      '2026-01-01',
      '2026-12-31',
      { Derived: [amount('1'), amount('2', 'USD')] },
      ['bill'],
    ],
  ])('none when %s', (_, from, until, stated, counted) => {
    expect(spreadNote(countedRow(bill(from, until, stated), counted), '2026')).toBeNull();
  });
});
