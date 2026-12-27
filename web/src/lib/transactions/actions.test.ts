import { expect, test } from 'vitest';
import { ApiError, type BcError, type TransactionProvenance } from '#lib/api/generated/contract.ts';
import {
  actionErrorText,
  alreadyReversed,
  deletedText,
  deleteHeadline,
  deleteWarnings,
  type Lookup,
  mayBeImported,
  reverseHeadline,
  reverseWarnings,
} from './actions.ts';

test.each<[string, Lookup<TransactionProvenance>, string, boolean]>([
  ['loading', undefined, 'Checking import history…', false],
  ['by hand', { rows: 0, accounts: [] }, 'Delete this transaction?', false],
  ['one account', { rows: 1, accounts: ['Bank'] }, 'Imported from Bank.', true],
  ['two accounts', { rows: 2, accounts: ['Bank', 'Card'] }, 'Imported from Bank, Card.', true],
  ['failed', 'failed', 'Delete this transaction? Its import history could not be read.', true],
])('a delete with its import history %s', (_, provenance, headline, both) => {
  expect(deleteHeadline(provenance)).toBe(headline);
  expect(mayBeImported(provenance)).toBe(both);
});

const RECONCILED = 'This transaction is reconciled; deleting it changes a reconciled balance.';
const DISCARDED = 'Unsaved edits will be discarded.';
test.each([
  [false, false, []],
  [true, false, [RECONCILED]],
  [false, true, [DISCARDED]],
  [true, true, [RECONCILED, DISCARDED]],
])('a delete warns, reconciled %s and dirty %s', (reconciled, dirty, warnings) => {
  expect(deleteWarnings(reconciled, dirty)).toEqual(warnings);
});

const SKIPPED =
  'A re-import will skip it; `borrow-checker import rejected release t1` undoes that.';
test.each([
  [2, 0, 0, `Deleted. ${SKIPPED}`],
  [0, 2, 0, 'Deleted. A re-import will recreate it.'],
  [0, 0, 0, 'Transaction deleted.'],
  [0, 0, 1, 'Transaction deleted, and its reversal.'],
  [0, 0, 2, 'Transaction deleted, and 2 reversals.'],
  [0, 2, 1, 'Deleted, and its reversal. A re-import will recreate it.'],
  [1, 0, 1, `Deleted, and its reversal. ${SKIPPED}`],
])(
  'a delete that kept %i references, forgot %i and took %i reversals',
  (kept, forgotten, reversals, text) => {
    const outcome = {
      references_kept: kept,
      references_forgotten: forgotten,
      reversals_deleted: reversals,
    };
    expect(deletedText(outcome, 't1')).toBe(text);
  },
);

const ASK = 'Add a reversing transaction dated 2026-03-14?';
const REVERSED = 'This transaction has already been reversed.';
const UNCHECKED = "Couldn't check whether this was already reversed.";
const LEFT_OUT = 'Unsaved edits are not part of the reversal; it negates the saved transaction.';
test.each<[Lookup<boolean>, boolean, string, string[]]>([
  [undefined, false, 'Checking for an earlier reversal…', []],
  [undefined, true, 'Checking for an earlier reversal…', [LEFT_OUT]],
  [false, false, ASK, []],
  [false, true, ASK, [LEFT_OUT]],
  [true, false, ASK, [REVERSED]],
  [true, true, ASK, [REVERSED, LEFT_OUT]],
  ['failed', false, ASK, [UNCHECKED]],
  ['failed', true, ASK, [UNCHECKED, LEFT_OUT]],
])('a reversal, reversed before %s and dirty %s', (reversed, dirty, headline, warnings) => {
  expect(reverseHeadline('2026-03-14', reversed)).toBe(headline);
  expect(reverseWarnings(reversed, dirty)).toEqual(warnings);
});

test('an audit trail with a reverse entry is of a reversed transaction', () => {
  const entry = (kind: string) => ({ time: '2026-01-01T00:00:00Z', kind, message: 'm' });
  expect(alreadyReversed([entry('create'), entry('reverse')])).toBe(true);
  expect(alreadyReversed([entry('create')])).toBe(false);
});

test.each<['delete' | 'reverse', BcError, string]>([
  ['delete', { kind: 'not_found', detail: 't1' }, "Couldn't delete: it no longer exists."],
  ['reverse', { kind: 'validation', detail: 'no postings' }, "Couldn't reverse: no postings"],
  [
    'delete',
    { kind: 'conflict', detail: 't1' },
    "Couldn't delete: it changed since you opened it. Reload and try again.",
  ],
  [
    'reverse',
    { kind: 'internal', detail: 'disk full' },
    "Couldn't reverse: internal error: disk full",
  ],
])('a %s refused with %o', (verb, error, text) => {
  expect(actionErrorText(verb, new ApiError(error))).toBe(text);
});
