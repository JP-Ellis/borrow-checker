/**
 * The URL query string as the source of the palette query, the accounts
 * display window and a transaction to open:
 * `?q=<query>&period=<granularity>&start=<YYYY-MM-DD>&tx=<id>`.
 */
import type { IsoDate, Period } from '#lib/api/generated/contract.ts';
import { isIsoDate, type PeriodDefaults, periodFromName, periodName } from '#lib/period.ts';
import { type DisplayWindow, periodWindow, windowLabel } from '#lib/wasm.ts';

export type { DisplayWindow };

/** `localStorage` key holding the last location, replayed on a cold start. */
export const LAST_LOCATION_KEY = 'bc.last_location';

/** `sessionStorage` key marking a tab that has loaded the app before. */
export const TAB_SEEN_KEY = 'bc.tab_seen';

export interface UrlState {
  /** The palette query as typed; empty for no filter. */
  query: string;
  window: DisplayWindow;
  /** A transaction the register opens once its rows load, then drops. */
  tx: string | null;
  /**
   * Parameters a page reads and this state does not, each `key=value` as the
   * URL spelled it. They follow this state's own parameters.
   */
  pageParams: string[];
}

/** No filter, all time. */
export const EMPTY_URL_STATE: UrlState = {
  query: '',
  window: { kind: 'all_time' },
  tx: null,
  pageParams: [],
};

/**
 * `state` with no transaction to open. Every write but the link opener's goes
 * through this, so a `tx` is consumed once.
 */
export function withoutTx(state: UrlState): UrlState {
  return { ...state, tx: null };
}

// MARK: Codec

/**
 * Reads a search string, with or without its leading `?`.
 *
 * An unknown `period`, a bad `start` or only one of the pair reads as all time.
 * `start` snaps to its period. `canonical` is whether `toSearch` would write
 * the same string.
 */
export function parseSearch(
  search: string,
  defaults: PeriodDefaults,
): { state: UrlState; canonical: boolean } {
  const raw = withoutPrefix(search);
  const own = { q: '', period: '', start: '', tx: '' };
  const pageParams: string[] = [];
  for (const pair of raw.split('&')) {
    if (pair === '') continue;
    const [rawKey, rawValue] = splitOnce(pair, '=');
    const key = decode(rawKey);
    if (key === 'q' || key === 'period' || key === 'start' || key === 'tx') {
      own[key] = decode(rawValue);
    } else {
      pageParams.push(pair);
    }
  }
  const period = periodFromName(own.period, defaults);
  const state: UrlState = {
    query: own.q,
    window:
      period !== null && isIsoDate(own.start)
        ? latestWindow(period, own.start)
        : { kind: 'all_time' },
    tx: own.tx === '' ? null : own.tx,
    pageParams,
  };
  return { state, canonical: toSearch(state) === (raw === '' ? '' : `?${raw}`) };
}

/**
 * The canonical search string: empty, or `?` and the non-empty parameters in
 * the order `q`, `period`, `start`, `tx`, then the page's own.
 */
export function toSearch(state: UrlState): string {
  const parts: string[] = [];
  if (state.query.trim() !== '') {
    parts.push(`q=${encodeQuery(state.query)}`);
  }
  if (state.window.kind === 'period') {
    parts.push(`period=${periodName(state.window.period)}`, `start=${state.window.start}`);
  }
  if (state.tx !== null) parts.push(`tx=${encodeComponent(state.tx)}`);
  parts.push(...state.pageParams);
  return parts.length === 0 ? '' : `?${parts.join('&')}`;
}

/** Escapes all but letters and digits, as the palette query is spelled. */
export function encodeQuery(query: string): string {
  return encodeComponent(query).replace(/[-_.~]/g, percent);
}

/** Escapes all but letters, digits and `-_.~`. */
export function encodeComponent(text: string): string {
  // `encodeURIComponent` throws on half a surrogate pair.
  return encodeURIComponent(text.toWellFormed()).replace(/[!*'()]/g, percent);
}

/** The escape of one ASCII punctuation character. */
function percent(char: string): string {
  return `%${char.charCodeAt(0).toString(16).toUpperCase()}`;
}

const UTF_8 = new TextDecoder('utf-8', { ignoreBOM: true });

/**
 * Decodes one component; `+` reads as a space, as browsers do. A `%` that
 * starts no escape stays, and bytes that are not UTF-8 read as U+FFFD.
 */
function decode(component: string): string {
  return component
    .replaceAll('+', ' ')
    .replace(/(?:%[\da-f]{2})+/gi, (escapes) =>
      UTF_8.decode(Uint8Array.from(escapes.slice(1).split('%'), (hex) => parseInt(hex, 16))),
    );
}

/** The search string of an in-app location, without its `?`. */
export function searchOf(location: string): string {
  return splitOnce(location, '?')[1];
}

function splitOnce(text: string, separator: string): [before: string, after: string] {
  const at = text.indexOf(separator);
  return at === -1 ? [text, ''] : [text.slice(0, at), text.slice(at + separator.length)];
}

function withoutPrefix(search: string): string {
  return search.startsWith('?') ? search.slice(1) : search;
}

// MARK: Windows and links

/** The `period` window that holds `date`. */
export function latestWindow(period: Period, date: IsoDate): DisplayWindow {
  return { kind: 'period', period, start: periodWindow(period, date).start };
}

/**
 * The state that opens transaction `tx`, dated `date`, on another page.
 *
 * The query stays, so a filter that hides the row stays too. A period window
 * moves to the one holding `date`. All time becomes the month holding `date`,
 * so the row lands on the register's first page. The page's own parameters are
 * dropped.
 */
export function transactionLinkState(current: UrlState, tx: string, date: IsoDate): UrlState {
  const period: Period =
    current.window.kind === 'period' ? current.window.period : { type: 'monthly' };
  return { query: current.query, window: latestWindow(period, date), tx, pageParams: [] };
}

// MARK: Cold start

/** Whether `path` is a QA page, which is never mirrored or replayed. */
function isQaRoute(path: string): boolean {
  return path === '/__test' || path.startsWith('/__test/');
}

/** The location to keep for a cold start, or `null` on a QA page. */
export function mirrorEntry(pathname: string, search: string): string | null {
  if (isQaRoute(pathname)) return null;
  const bare = withoutPrefix(search);
  return bare === '' ? pathname : `${pathname}?${bare}`;
}

/**
 * The saved location to replay when a tab's first load lands at bare `/`, or
 * `null` to stay. `tabSeen` marks a reload.
 */
export function shouldReplay(
  pathname: string,
  search: string,
  saved: string | null,
  tabSeen: boolean,
): string | null {
  if (tabSeen || pathname !== '/' || withoutPrefix(search) !== '' || saved === null) return null;
  // A browser reads `\` as `/`, so `/\host` would leave the app.
  const inApp = saved.startsWith('/') && !saved.startsWith('//') && !saved.includes('\\');
  return inApp && saved !== '/' && !isQaRoute(splitOnce(saved, '?')[0]) ? saved : null;
}

/** The restore toast's text, or `null` when no filter came back. */
export function restoreMessage(state: UrlState): string | null {
  const parts: string[] = [];
  if (state.query.trim() !== '') parts.push(state.query);
  if (state.window.kind === 'period') {
    parts.push(windowLabel(state.window.period, state.window.start));
  }
  return parts.length === 0 ? null : `Restored filter: ${parts.join(' · ')}`;
}
