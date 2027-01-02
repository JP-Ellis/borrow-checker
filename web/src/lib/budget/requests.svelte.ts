/** The budget page's requests, which follow its window and the global filter. */
import {
  type BudgetOverview,
  type BudgetRevisionView,
  type BudgetRowTransaction,
  call,
  type NativePeriodRow,
} from '#lib/api/generated/contract.ts';
import { current, type Loaded } from '#lib/requests.svelte.ts';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import { stepWindow } from '#lib/wasm.ts';
import { budgetFilter } from './query.ts';
import { useBudgetView } from './view.svelte.ts';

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
