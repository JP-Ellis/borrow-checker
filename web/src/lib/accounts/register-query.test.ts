import { expect, test } from 'vitest';
import type { AccountNode, DecimalString, Period } from '#lib/api/generated/contract.ts';
import type { DisplayWindow } from '#lib/wasm.ts';
import { registerFilter, statsArgs, windowYear } from './register-query.ts';

const ALL_TIME: DisplayWindow = { kind: 'all_time' };
const show = (period: Period, start: string): DisplayWindow => ({ kind: 'period', period, start });
const JUNE = show({ type: 'monthly' }, '2026-06-01');

const amount = (currency_code: string) => ({ value: '1' as DecimalString, currency_code });
const NODE: AccountNode = {
  id: 'bank',
  name: 'Bank',
  mask: null,
  balance: amount('USD'),
  rollup: [amount('AUD'), amount('USD')],
  rollup_archived: [],
  has_sub_accounts: false,
  has_postings: true,
  parent_id: null,
  account_type: 'Asset',
  tags: [],
  opened_on: null,
  closed_on: null,
};

test.each([
  {
    name: 'the window, with an open-ended text query',
    query: 'account:Assets:BankA coles',
    window: JUNE,
    register: ['2026-06-01', '2026-07-01'],
    stats: ['2026-06-01', '2026-07-01'],
    membership: 'account:Assets:BankA coles',
  },
  {
    name: 'no bounds for all time',
    query: 'coles',
    window: ALL_TIME,
    register: [null, null],
    stats: [null, null],
    membership: 'coles',
  },
  {
    name: 'a top-level date over the window',
    query: 'date:>=2026-03-10 coles',
    window: JUNE,
    register: [null, null],
    stats: ['2026-03-10', null],
    membership: 'coles',
  },
  {
    name: 'a nested date over the window',
    query: 'coffee or date:2026',
    window: JUNE,
    register: [null, null],
    stats: [null, null],
    membership: 'coffee or date:2026',
  },
  {
    name: 'no membership filter for dates alone',
    query: 'date:2026',
    window: JUNE,
    register: [null, null],
    stats: ['2026-01-01', '2027-01-01'],
    membership: null,
  },
])('the requests take $name', ({ query, window, register, stats, membership }) => {
  const [date_from, date_until] = register;
  expect(registerFilter(query, window)).toEqual({ query, date_from, date_until });

  const [from, until] = stats;
  expect(statsArgs(query, window, NODE, true)).toMatchObject({
    date_from: from,
    date_until: until,
    filter: membership === null ? null : { query: membership, date_from: null, date_until: null },
  });
});

test.each([
  ['the roll-up', NODE, true, 'AUD'],
  ['the account alone', NODE, false, 'USD'],
  ['an account with no figure', { ...NODE, rollup: [] }, true, null],
])('the figures of %s keep its commodity', (_, node, include, commodity) => {
  expect(statsArgs('', ALL_TIME, node, include)).toMatchObject({
    account_id: 'bank',
    include_descendants: include,
    commodity,
  });
});

const FY: Period = { type: 'financial_year', start_month: 7, start_day: 1 };

test.each([
  ['all time', ALL_TIME, null],
  ['a month', JUNE, '2026'],
  ['the last month of a year', show({ type: 'monthly' }, '2025-12-01'), '2025'],
  ['a calendar year', show({ type: 'calendar_year' }, '2026-01-01'), '2026'],
  ['a financial year', show(FY, '2025-07-01'), null],
  ['a week across new year', show({ type: 'weekly' }, '2025-12-29'), null],
])('windowYear of %s', (_, window, expected) => {
  expect(windowYear(window)).toBe(expected);
});
