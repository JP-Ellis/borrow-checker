import { createContext, untrack } from 'svelte';
import type { Filter } from '#lib/api/generated/contract.ts';
import type { PeriodDefaults } from '#lib/period.ts';
import {
  type DisplayWindow,
  parseSearch,
  toSearch,
  type UrlState,
  withoutTx,
} from '#lib/url-state.ts';
import { commitQuery, type EditTarget, removeConjunct } from '#lib/wasm.ts';

/** Whether a write adds a history entry or overwrites the current one. */
export type HistoryMode = 'push' | 'replace';

/** The parts of the URL the store reads. */
export interface AppLocation {
  readonly pathname: string;
  readonly search: string;
}

/**
 * The global filter, read from the URL. Every write is a navigation, so back
 * and forward restore earlier states.
 */
export class FilterStore {
  readonly #location: () => AppLocation;
  readonly #navigate: (url: string, history: HistoryMode) => void;
  readonly #state: UrlState;
  /** The URL's query as typed, whether or not it parses, with no date bounds. */
  readonly filter: Filter;

  /**
   * `location` is read reactively. `navigate` receives an in-app URL.
   */
  constructor(
    location: () => AppLocation,
    navigate: (url: string, history: HistoryMode) => void,
    defaults: PeriodDefaults,
  ) {
    this.#location = location;
    this.#navigate = navigate;
    // A string of its own, so a change of page alone recomputes nothing below.
    const search = $derived(location().search);
    this.#state = $derived(parseSearch(search, defaults).state);
    const query = $derived(this.#state.query);
    this.filter = $derived({ query, date_from: null, date_until: null });
  }

  /** The accounts page's display window. */
  get window(): DisplayWindow {
    return this.#state.window;
  }

  /** The transaction the accounts register should open. */
  get tx(): string | null {
    return this.#state.tx;
  }

  /** The whole URL state, read without tracking it. */
  get current(): UrlState {
    return untrack(() => this.#state);
  }

  /** Shows `next` on the current page; does nothing when it is already current. */
  set(next: UrlState, history: HistoryMode): void {
    if (toSearch(next) === toSearch(this.current)) return;
    this.open(untrack(this.#location).pathname, next, history);
  }

  /** Shows `next` on `path`, which has no query string of its own. */
  open(path: string, next: UrlState, history: HistoryMode): void {
    this.#navigate(`${path}${toSearch(next)}`, history);
  }

  /** Moves the accounts page's display window. */
  setWindow(window: DisplayWindow, history: HistoryMode): void {
    this.set({ ...withoutTx(this.current), window }, history);
  }

  /** Removes the chip whose `text` is `conjunct`. */
  removeChip(conjunct: string): void {
    this.#setQuery(removeConjunct(this.current.query, conjunct));
  }

  /**
   * Puts `added`, a query that parses, where `target` points in the stored one.
   * A blank `added` removes what `target` names.
   */
  commit(target: EditTarget, added: string): void {
    this.#setQuery(commitQuery(this.current.query, target, added));
  }

  #setQuery(query: string): void {
    this.set({ ...withoutTx(this.current), query }, 'push');
  }

  /** Drops the transaction to open from the current history entry. */
  clearTx(): void {
    this.set(withoutTx(this.current), 'replace');
  }

  /** A link to `path` that keeps the filter and window. */
  href(path: string): string {
    return `${path}${toSearch(withoutTx(this.#state))}`;
  }
}

export const [useFilter, provideFilter] = createContext<FilterStore>();
