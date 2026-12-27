/** Building a `Period` from its name and the configured settings. */
import type { IsoDate, Period, SettingsInfo } from '#lib/api/generated/contract.ts';

/** The configured values a period needs but its name alone does not carry. */
export interface PeriodDefaults {
  /** 1 to 12. */
  fyStartMonth: number;
  /** 1 to 28. */
  fyStartDay: number;
  fortnightlyAnchor: IsoDate | null;
}

/** The server's own defaults: 1 July, no anchor. */
export const FALLBACK_PERIOD_DEFAULTS: PeriodDefaults = {
  fyStartMonth: 7,
  fyStartDay: 1,
  fortnightlyAnchor: null,
};

/** The configured defaults. An anchor that is not a date reads as unset. */
export function periodDefaults(settings: SettingsInfo): PeriodDefaults {
  const anchor = settings.fortnightly_anchor;
  return {
    fyStartMonth: settings.financial_year_start_month,
    fyStartDay: settings.financial_year_start_day,
    fortnightlyAnchor: anchor !== null && isIsoDate(anchor) ? anchor : null,
  };
}

/** Whether `text` is a real day written `YYYY-MM-DD`. */
export function isIsoDate(text: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(text)) return false;
  // `toJSON` is `null` for an invalid date. An engine may instead roll
  // 30 February over into March.
  const day: string | null = new Date(`${text}T00:00:00Z`).toJSON();
  return day?.startsWith(text) ?? false;
}

/**
 * The period a URL or a `<select>` names, or `null` for an unknown name.
 * `fortnightly` needs a configured anchor.
 */
export function periodFromName(name: string, defaults: PeriodDefaults): Period | null {
  const { fyStartMonth: start_month, fyStartDay: start_day, fortnightlyAnchor: anchor } = defaults;
  switch (name) {
    case 'weekly':
    case 'monthly':
    case 'quarterly':
    case 'calendar_year':
      return { type: name };
    case 'fortnightly':
      return anchor === null ? null : { type: name, anchor };
    case 'financial_quarter':
    case 'financial_year':
      return { type: name, start_month, start_day };
    default:
      return null;
  }
}

/** The name `periodFromName` reads. A period with none reads as `monthly`. */
export function periodName(period: Period): string {
  return period.type === 'daily' || period.type === 'custom' ? 'monthly' : period.type;
}
