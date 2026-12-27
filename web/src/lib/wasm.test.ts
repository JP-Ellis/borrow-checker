/** That values cross the `bc-wasm` boundary intact. Its rules have Rust tables. */
import { expect, test } from 'vitest';
import type { DecimalString, Period } from '#lib/api/generated/contract.ts';
import { type DisplayMeta, formatAmount, type Notation, periodWindow } from '#lib/wasm.ts';

const AUD: DisplayMeta = {
  code: 'AUD',
  symbol: 'A$',
  decimals: 2,
  is_iso: true,
  symbol_after: false,
};
const POINTS: DisplayMeta = { ...AUD, code: 'POINTS', symbol: '★', decimals: 0, is_iso: false };
const GRAMS: DisplayMeta = {
  code: 'GOLD',
  symbol: 'g',
  decimals: 3,
  is_iso: false,
  symbol_after: true,
};

test.each<[string, string, DisplayMeta, Notation, string]>([
  ['an ISO currency', '1234.5', AUD, 'standard', '+A$1,234.50'],
  ['a negative', '-1234.5', AUD, 'standard', '\u2212A$1,234.50'],
  ['a magnitude', '1234.5', AUD, 'magnitude', 'A$1,234.50'],
  ['a compact figure', '43210', AUD, 'compact', '+A$43.2K'],
  ['a non-ISO commodity', '1500', POINTS, 'standard', '+★1,500'],
  ['a symbol after the amount', '1.5', GRAMS, 'standard', '+1.500\u00a0g'],
  ['zero after rounding', '-0.004', AUD, 'standard', 'A$0.00'],
  [
    'more digits than a float holds',
    '12345678901234567.89',
    AUD,
    'standard',
    '+A$12,345,678,901,234,567.89',
  ],
])('formatAmount writes %s', (_, value, meta, notation, expected) => {
  const amount = { value: value as DecimalString, currency_code: meta.code };
  expect(formatAmount(amount, meta, notation)).toBe(expected);
});

test.each<[string, Period, string, string]>([
  [
    'a financial year',
    { type: 'financial_year', start_month: 7, start_day: 1 },
    '2025-07-01',
    '2026-07-01',
  ],
  ['a fortnight', { type: 'fortnightly', anchor: '2026-03-02' }, '2026-03-16', '2026-03-30'],
])('periodWindow bounds %s', (_, period, start, until) => {
  expect(periodWindow(period, '2026-03-20')).toEqual({ start, until });
});
