import { expect, test } from 'vitest';
import type { DecimalString, ReportCell } from '#lib/api/generated/contract.ts';
import { commodity } from '#lib/testing/definitions.ts';
import { amountCell } from '#lib/testing/reports.ts';
import { cellText } from './cell.ts';

const CURRENCIES = [
  commodity('AUD', 'A$'),
  commodity('POINTS', '★', { decimals: 0, is_iso: false }),
];
const decimal = (text: string) => text as DecimalString;

test.each<[ReportCell, string]>([
  ['empty', ''],
  [{ percent: decimal('0.125') }, '12.5%'],
  [{ number: decimal('3') }, '3'],
  [{ date: '2026-12-15' }, '2026-12-15'],
  [{ account: 'Liabilities :: Card' }, 'Liabilities :: Card'],
  [{ tag: 'trip:example' }, 'trip:example'],
  [{ text: '<b>x</b>' }, '<b>x</b>'],
  [amountCell('55.00'), 'A$55.00'],
  [amountCell('-10.00'), '\u2212A$10.00'],
  [amountCell('1500', 'POINTS'), '★1,500'],
])('%j reads as %j', (cell, text) => {
  expect(cellText(cell, CURRENCIES)).toBe(text);
});
