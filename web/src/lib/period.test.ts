import { expect, test } from 'vitest';
import type { SettingsInfo } from '#lib/api/generated/contract.ts';
import { isIsoDate, periodDefaults } from '#lib/period.ts';

test.each([
  ['a date', '2026-03-02', '2026-03-02'],
  ['garbage', 'not-a-date', null],
  ['unset', null, null],
])('an anchor that is %s', (_, fortnightly_anchor, fortnightlyAnchor) => {
  const settings: SettingsInfo = {
    financial_year_start_month: 1,
    financial_year_start_day: 2,
    fortnightly_anchor,
    display_commodity: 'AUD',
    db_path: 'ledger.db',
    plugin_paths: [],
    config_file_path: null,
  };
  expect(periodDefaults(settings)).toEqual({ fyStartMonth: 1, fyStartDay: 2, fortnightlyAnchor });
});

test.each([
  ['2024-02-29', true],
  ['2025-02-29', false],
  ['2025-02-30', false],
  ['2025-13-01', false],
  ['2025-1-1', false],
  ['20250101', false],
])('%s is a date: %s', (text, expected) => {
  expect(isIsoDate(text)).toBe(expected);
});
