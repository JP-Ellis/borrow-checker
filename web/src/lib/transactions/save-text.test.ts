import { expect, test } from 'vitest';
import {
  type Amount,
  ApiError,
  type BcError,
  type WarningKind,
} from '#lib/api/generated/contract.ts';
import { amount } from '#lib/testing/accounts.ts';
import { CONFLICT, refreshErrorText, saveErrorText, saveWarning } from './save-text.ts';

test.each<[string, WarningKind, Amount[], string]>([
  [
    'its amounts',
    'unbalanced',
    [amount('1'), amount('-1', 'USD')],
    'unbalanced by +A$1.00, −$1.00',
  ],
  ['its text when no amount fits', 'unbalanced', [], "the server's text"],
  ['its text for another kind', 'posting_after_account_closed', [], "the server's text"],
])('a warning shows %s', (_, kind, amounts, text) => {
  const warning = { kind, amounts, account_id: 'a', message: "the server's text" };
  expect(saveWarning(warning, [])).toEqual({ account: 'a', text });
});

test.each<[BcError, string]>([
  [{ kind: 'conflict', detail: 't' }, CONFLICT],
  [{ kind: 'validation', detail: 'no postings' }, "Couldn't save: no postings"],
  [
    { kind: 'signed_out' },
    "Couldn't save: your sign-in has expired. Open this site in a new tab to sign in, then try again.",
  ],
  [{ kind: 'internal', detail: 'disk full' }, "Couldn't save changes: internal error: disk full"],
])('a save refused with %o', (error, text) => {
  expect(saveErrorText(new ApiError(error))).toBe(text);
});

test('a failed refresh says what was saved and ends its detail once', () => {
  const cause = new ApiError({ kind: 'internal', detail: 'gone.' });
  expect(refreshErrorText(cause, true)).toBe(
    'Saved, but couldn\'t refresh the transaction: internal error: gone. Use "Discard and reload" to keep editing.',
  );
  expect(refreshErrorText(cause, false)).toMatch(
    /^Saved, but the status change was not\. Couldn't/,
  );
});
