import { describe, expect, test } from 'vitest';
import type { BudgetPatch, BudgetRevisionView } from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { amount } from '#lib/testing/accounts.ts';
import { budgetRevision } from '#lib/testing/budget.ts';
import {
  addSeed,
  type DraftDefaults,
  draftOf,
  isStale,
  patchBetween,
  type RevisionDraft,
  readDraft,
} from './revision-draft.ts';

const DEFAULTS: DraftDefaults = {
  currency: 'NZD',
  intent: 'goal',
  period: FALLBACK_PERIOD_DEFAULTS,
};
/** A revision with every field set, its target written as an expression. */
const FULL = budgetRevision({
  name: 'Food',
  target: amount('7.50', 'USD'),
  target_expr: '(30.00 / 4)',
  intent: 'estimate',
  period: { type: 'custom', days: null, weeks: 6, months: null },
  rollover: 'cap_at_target',
  tag_filter: { id: 't1', path: 'person:alice' },
});

/** The draft of `revision` with `patch` typed into it, as content. */
function content(revision: BudgetRevisionView | null, patch: Partial<RevisionDraft> = {}) {
  const draft = draftOf(revision, revision?.effective_from ?? '2026-06-15', DEFAULTS);
  const read = readDraft({ ...draft, ...patch });
  if ('problem' in read) throw new Error(read.problem);
  return read.content;
}

test('an untouched form holds the revision as stored, its expression included', () => {
  expect(content(FULL)).toEqual({
    effective_from: '2026-01-01',
    name: 'Food',
    target: '(30.00 / 4)',
    target_currency: 'USD',
    intent: 'estimate',
    rollover: 'cap_at_target',
    period: { type: 'custom', days: null, weeks: 6, months: null },
    tag_filter: { id: 't1', path: 'person:alice' },
  });
  expect(content(budgetRevision({ target: amount('-500') })).target).toBe('-500');
});

test('a form with nothing to copy tracks monthly in the defaults', () => {
  expect(content(null)).toEqual({
    effective_from: '2026-06-15',
    name: null,
    target: null,
    target_currency: null,
    intent: 'goal',
    rollover: 'reset_to_zero',
    period: { type: 'monthly' },
    tag_filter: null,
  });
  expect(content(null, { target: ' 5 ' })).toMatchObject({ target: '5', target_currency: 'NZD' });
});

test.each<[string, Partial<RevisionDraft>, string | RegExp]>([
  ['no date', { effective: '' }, 'Effective date must be YYYY-MM-DD'],
  ['a day that is not', { effective: '2026-02-30' }, 'Effective date must be YYYY-MM-DD'],
  ['a decimal comma', { target: '1,50' }, /decimal point/],
  ['a cap on nothing', { target: ' ' }, 'Cap at target requires a target amount'],
])('a draft with %s does not save', (_, patch, problem) => {
  const read = readDraft({ ...draftOf(FULL, FULL.effective_from, DEFAULTS), ...patch });
  expect('problem' in read && read.problem).toMatch(problem);
});

describe('an amendment sends only what changed', () => {
  test.each<[string, Partial<RevisionDraft>, BudgetPatch | null]>([
    ['nothing', {}, {}],
    ['a name', { name: 'Meals' }, { name: 'Meals' }],
    ['no name', { name: ' ' }, { name: null }],
    ['a target', { target: '12' }, { target: { text: '12', currency_code: 'USD' } }],
    ['a currency', { currency: 'AUD' }, { target: { text: '(30.00 / 4)', currency_code: 'AUD' } }],
    [
      'no target',
      { target: '', rollover: 'carry_forward' },
      { target: null, rollover: 'carry_forward' },
    ],
    ['an intent', { intent: 'limit' }, { intent: 'limit' }],
    // These need the whole revision.
    ['a date', { effective: '2026-02-01' }, null],
    ['no tag', { tag: null }, null],
  ])('%s', (_, patch, expected) => {
    expect(patchBetween(content(FULL), content(FULL, patch))).toEqual(expected);
  });

  test('a period', () => {
    const { period } = draftOf(FULL, FULL.effective_from, DEFAULTS);
    expect(
      patchBetween(content(FULL), content(FULL, { period: { ...period, weeks: '8' } })),
    ).toBeNull();
  });
});

test.each<[string, BudgetRevisionView[], boolean]>([
  ['the window it is seen in', [{ ...FULL, window_overlap: null, sign_flip: true }], false],
  ['a target', [{ ...FULL, target: amount('9', 'USD'), target_expr: null }], true],
  ['an expression of equal value', [{ ...FULL, target_expr: '(15 / 2)' }], true],
  ['its removal', [budgetRevision({ id: 'rev-2' })], true],
])('a form goes stale on a change elsewhere: %s', (_, now, stale) => {
  expect(isStale(FULL, now)).toBe(stale);
});

test.each([
  ['2026-08-15', 'jul'],
  ['2026-10-01', 'oct'],
  ['2027-03-01', 'oct'],
  ['2026-01-01', 'jul'],
])('a revision added on %s copies the one from %s', (on, id) => {
  const revisions = [
    budgetRevision({ id: 'oct', effective_from: '2026-10-01' }),
    budgetRevision({ id: 'jul', effective_from: '2026-07-01' }),
  ];
  expect(addSeed(revisions, on)?.id).toBe(id);
  expect(addSeed([], on)).toBeNull();
});
