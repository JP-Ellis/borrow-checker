/** What the accounts page asks the server for, from the filter and the window. */
import type {
  AccountNode,
  Filter,
  GetAccountStatsArgs,
  IsoDate,
} from '#lib/api/generated/contract.ts';
import { type DisplayWindow, periodWindow, queryFacts } from '#lib/wasm.ts';

/** The register's filter. A `date` term anywhere in `query` replaces the window. */
export function registerFilter(query: string, window: DisplayWindow): Filter {
  const [date_from, date_until] = queryFacts(query).sets_dates ? [null, null] : bounds(window);
  return { query, date_from, date_until };
}

/**
 * The figures of `node`, in the commodity the sidebar shows for it. They cover
 * the query's top-level dates when it has any, all time when its only dates are
 * nested, and the window otherwise.
 */
export function statsArgs(
  query: string,
  window: DisplayWindow,
  node: AccountNode,
  includeDescendants: boolean,
): GetAccountStatsArgs {
  const { sets_dates, from, until, membership } = queryFacts(query);
  const [date_from, date_until] = sets_dates ? [from, until] : bounds(window);
  const shown = includeDescendants ? node.rollup[0] : node.balance;
  return {
    account_id: node.id,
    commodity: shown?.currency_code ?? null,
    include_descendants: includeDescendants,
    date_from,
    date_until,
    filter: membership === null ? null : { query: membership, date_from: null, date_until: null },
  };
}

function bounds(window: DisplayWindow): [from: IsoDate | null, until: IsoDate | null] {
  if (window.kind === 'all_time') return [null, null];
  const { start, until } = periodWindow(window.period, window.start);
  return [start, until];
}

/** The calendar year that holds the whole window, or `null`. */
export function windowYear(window: DisplayWindow): string | null {
  const [from, until] = bounds(window);
  if (from === null || until === null) return null;
  // `until` is the day after the last, so 1 January ends the year before it.
  const year = from.slice(0, 4);
  return until.startsWith(year) || until.endsWith('-01-01') ? year : null;
}
