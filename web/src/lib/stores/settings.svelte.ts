import { createContext } from 'svelte';
import { ApiError, call, type SettingsInfo } from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS, type PeriodDefaults, periodDefaults } from '#lib/period.ts';

export interface SettingsStore {
  readonly info: SettingsInfo;
  readonly periodDefaults: PeriodDefaults;
}

export const [useSettings, provideSettings] = createContext<SettingsStore>();

/**
 * What the shell runs on when `get_settings` fails: the server's defaults. The
 * database path stands in for one the browser cannot know.
 */
const FALLBACK_SETTINGS: SettingsInfo = {
  financial_year_start_month: FALLBACK_PERIOD_DEFAULTS.fyStartMonth,
  financial_year_start_day: FALLBACK_PERIOD_DEFAULTS.fyStartDay,
  fortnightly_anchor: FALLBACK_PERIOD_DEFAULTS.fortnightlyAnchor,
  display_commodity: 'AUD',
  db_path: 'borrow-checker.db',
  plugin_paths: [],
  config_file_path: null,
};

/** The settings, or the fallback and the message to show. Never rejects. */
export async function loadSettings(): Promise<{ info: SettingsInfo; loadError?: string }> {
  try {
    return { info: (await call('get_settings')).value };
  } catch (cause) {
    const reason = cause instanceof ApiError ? cause.message : String(cause);
    return {
      info: FALLBACK_SETTINGS,
      loadError: `Could not load settings; using defaults: ${reason}`,
    };
  }
}

export function settingsStore(info: SettingsInfo): SettingsStore {
  const defaults = periodDefaults(info);
  if (info.fortnightly_anchor !== null && defaults.fortnightlyAnchor === null) {
    console.warn(`fortnightly anchor "${info.fortnightly_anchor}" is not a YYYY-MM-DD date`);
  }
  return { info, periodDefaults: defaults };
}
