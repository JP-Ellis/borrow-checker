import type { SettingsInfo } from '#lib/api/generated/contract.ts';

/** The server's default settings, for tests and QA pages. */
export const SETTINGS: SettingsInfo = {
  financial_year_start_month: 7,
  financial_year_start_day: 1,
  fortnightly_anchor: null,
  display_commodity: 'AUD',
  db_path: 'ledger.db',
  plugin_paths: [],
  config_file_path: null,
};
