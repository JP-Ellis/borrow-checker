/** The budget page's requests, which follow its window and the global filter. */
import { on } from 'svelte/events';
import {
  type AccountNode,
  type BudgetOverview,
  type BudgetRevisionView,
  type BudgetRowTransaction,
  call,
  type NativePeriodRow,
  type Reply,
  type TagInfo,
} from '#lib/api/generated/contract.ts';
import { type Resource, resource } from '#lib/resource.svelte.ts';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import { stepWindow } from '#lib/wasm.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import { budgetFilter } from './query.ts';
import { useBudgetView } from './view.svelte.ts';

/** `value` is `undefined` until the reply for the window and filter shown arrives. */
export type Loaded<T> = Pick<Resource<unknown, T>, 'value' | 'error' | 'busy'>;

/** Loads the page's summary and tree. Call it while a component initialises. */
export function budgetOverview(): Loaded<BudgetOverview> {
  const view = useBudgetView();
  const filter = useFilter();
  return current(
    () => ({
      period_type: view.period,
      period_start: view.start,
      filter: budgetFilter(filter.filter.query ?? ''),
    }),
    (args) => call('get_budget_overview', args),
  );
}

/** Loads the budget's own periods inside the window shown. */
export function nativePeriods(budgetId: () => string): Loaded<NativePeriodRow[]> {
  const view = useBudgetView();
  const filter = useFilter();
  return current(
    () => ({
      budget_id: budgetId(),
      display_start: view.start,
      display_end: stepWindow(view.period, view.start, true),
      filter: budgetFilter(filter.filter.query ?? ''),
    }),
    (args) => call('get_native_periods', args),
  );
}

/** Loads the transactions that the tree's row counted in the window shown. */
export function rowTransactions(row: () => string): Loaded<BudgetRowTransaction[]> {
  const view = useBudgetView();
  const filter = useFilter();
  return current(
    () => ({
      row_id: row(),
      period_type: view.period,
      period_start: view.start,
      filter: budgetFilter(filter.filter.query ?? ''),
    }),
    (args) => call('get_budget_row_transactions', args),
  );
}

/** Loads the budget's revisions, oldest first, as the window shown sees them. */
export function budgetRevisions(budgetId: () => string): Loaded<BudgetRevisionView[]> {
  const view = useBudgetView();
  return current(
    () => ({
      budget_id: budgetId(),
      display_start: view.start,
      display_end: stepWindow(view.period, view.start, true),
    }),
    (args) => call('list_budget_revisions', args),
  );
}

export function allAccounts(): Loaded<AccountNode[]> {
  return current(
    () => ({}),
    () => call('list_accounts'),
  );
}

export function allTags(): Loaded<TagInfo[]> {
  return current(
    () => ({}),
    () => call('list_tags'),
  );
}

/**
 * Loads `run(args())`, and again after a write and when the window regains
 * focus. A reload of the same `args` keeps the last reply on show, even one
 * that fails.
 */
function current<A, T>(args: () => A, run: (args: A) => Promise<Reply<T>>): Loaded<T> {
  const writes = useWriteEpoch();
  const loaded = resource(
    () => ({ args: args(), writes: writes.value }),
    async (key) => (await run(key.args as A)).value,
  );
  // Another window may have changed the ledger.
  $effect(() => on(window, 'focus', () => loaded.refetch()));
  const answers = $derived(JSON.stringify(loaded.valueKey?.args) === JSON.stringify(args()));
  return {
    get value() {
      return answers ? loaded.value : undefined;
    },
    get error() {
      return loaded.error;
    },
    get busy() {
      return loaded.busy;
    },
  };
}
