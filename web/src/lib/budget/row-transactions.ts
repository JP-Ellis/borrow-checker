/** What a budget's transaction list derives from its rows. */
import type { Amount, BudgetRowTransaction, IsoDate } from '#lib/api/generated/contract.ts';

/**
 * The year of `start` when every row falls in it, else `null`. A spread can
 * list a transaction dated outside the window.
 */
export function sharedYear(rows: readonly BudgetRowTransaction[], start: IsoDate): string | null {
  const year = yearOf(start);
  return rows.every(({ transaction }) => yearOf(transaction.date) === year) ? year : null;
}

/** A spread posting's full amount and the days it covers. */
export interface SpreadNote {
  amount: Amount;
  /** Such as `1 Jan–31 Dec`. Both ends name their year unless it is the window's. */
  range: string;
}

/** The note of a row that counted exactly one posting, when that one is spread. */
export function spreadNote(
  { transaction, counted }: BudgetRowTransaction,
  windowYear: string,
): SpreadNote | null {
  const [posting, another] = transaction.postings.filter(({ id }) => counted.includes(id));
  if (posting === undefined || another !== undefined) return null;
  const { spread_from: from, spread_until: until } = posting;
  if (from === null || until === null || from > until) return null;
  const amount = singleAmount(posting.amount);
  if (amount === null) return null;
  const withYear = yearOf(from) !== windowYear || yearOf(until) !== windowYear;
  return { amount, range: `${dayText(from, withYear)}–${dayText(until, withYear)}` };
}

function singleAmount(
  amount: BudgetRowTransaction['transaction']['postings'][number]['amount'],
): Amount | null {
  if (amount === 'Ambiguous') return null;
  if ('Stored' in amount) return amount.Stored;
  const [single, another] = amount.Derived;
  return single === undefined || another !== undefined ? null : single;
}

function yearOf(date: IsoDate): string {
  return date.slice(0, 4);
}

const MONTHS = 'Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec'.split(' ');
const MONTH_NAMES = new Map(MONTHS.map((name, i) => [String(i + 1).padStart(2, '0'), name]));

function dayText(date: IsoDate, withYear: boolean): string {
  const [year = '', month = '', day = ''] = date.split('-');
  const text = `${day.replace(/^0/, '')} ${MONTH_NAMES.get(month) ?? month}`;
  return withYear ? `${text} ${year}` : text;
}
