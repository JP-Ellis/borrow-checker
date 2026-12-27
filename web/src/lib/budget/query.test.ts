import { expect, test } from 'vitest';
import { budgetFilter, inertHint } from './query.ts';

test.each<[string, string | null]>([
  ['', null],
  ['date:2026', null],
  ['date:2026 rent', 'rent'],
  ['(open', '(open'],
])('the query %j is sent as %j', (query, sent) => {
  expect(budgetFilter(query)).toEqual(
    sent === null ? null : { query: sent, date_from: null, date_until: null },
  );
});

test.each<[string, string | null]>([
  ['rent', null],
  [
    'date:>=2026-01-01 rent',
    'Date and balance filters don’t apply to budgets — ignoring date:>=2026-01-01; using the selected period.',
  ],
  [
    'rent or status:unbalanced',
    'Date and balance terms under “or” or “-”, or inside “any:(…)”, still apply to budgets.',
  ],
  [
    'rent (x date:2026)',
    'Date and balance filters don’t apply to budgets — ignoring date:2026; using the selected period.',
  ],
])('the hint for %j is %j', (query, hint) => {
  expect(inertHint(query)).toBe(hint);
});
