/** What the budget page does with the global filter. */
import type { Filter } from '#lib/api/generated/contract.ts';
import { queryFacts } from '#lib/wasm.ts';

/**
 * The filter the page sends for `query`, or `null` when nothing is left of it.
 * The period on the page sets the dates, so the query's own dates and balance
 * statuses are left out.
 */
export function budgetFilter(query: string): Filter | null {
  const sent = queryFacts(query).budget.query;
  return sent === '' ? null : { query: sent, date_from: null, date_until: null };
}

/** What to tell the user about terms the page ignores, or `null`. */
export function inertHint(query: string): string | null {
  const { stripped, nested } = queryFacts(query).budget;
  const sentences: string[] = [];
  if (stripped.length > 0) {
    sentences.push(
      `Date and balance filters don’t apply to budgets — ignoring ${stripped.join(' ')}; using the selected period.`,
    );
  }
  if (nested) {
    sentences.push(
      'Date and balance terms under “or” or “-”, or inside “any:(…)”, still apply to budgets.',
    );
  }
  return sentences.length === 0 ? null : sentences.join(' ');
}
