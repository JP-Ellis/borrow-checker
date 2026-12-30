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

/** Every name `periodFromName` reads, in the order a `<select>` lists them. */
const PERIOD_OPTIONS: readonly PeriodOption[] = [
  ['weekly', 'Weekly'],
  ['fortnightly', 'Fortnightly'],
  ['monthly', 'Monthly'],
  ['quarterly', 'Quarterly'],
  ['financial_quarter', 'Financial Quarter'],
  ['financial_year', 'Financial Year'],
  ['calendar_year', 'Calendar Year'],
];

/** A period's name, and the text that stands for it. */
export type PeriodOption = readonly [name: string, label: string];

/** The periods to offer. `defaults` with no anchor cannot start a fortnight. */
export function periodOptions(defaults: PeriodDefaults): PeriodOption[] {
  return PERIOD_OPTIONS.filter(([name]) => periodFromName(name, defaults) !== null);
}

/** The day `now` falls on in the local time zone. */
export function isoDate(now: Date): IsoDate {
  const pad = (part: number, width: number) => String(part).padStart(width, '0');
  return [pad(now.getFullYear(), 4), pad(now.getMonth() + 1, 2), pad(now.getDate(), 2)].join('-');
}

/** Today in the browser's time zone. */
export function today(): IsoDate {
  return isoDate(new Date());
}
