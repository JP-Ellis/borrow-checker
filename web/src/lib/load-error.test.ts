import { expect, test } from 'vitest';
import { ApiError, type BcError } from '#lib/api/generated/contract.ts';
import { loadErrorText } from './load-error.ts';

test.each<[string, BcError, string]>([
  [
    'a refused filter',
    {
      kind: 'query',
      detail: [{ start: 0, end: 5, message: "unknown key '@pyee'" }],
    },
    "The filter didn’t run: unknown key '@pyee' (at “@pyee”).",
  ],
  [
    'any other failure',
    { kind: 'internal', detail: 'disk full' },
    "Couldn't load transactions: internal error: disk full",
  ],
])('the text of %s', (_, error, expected) => {
  expect(loadErrorText("Couldn't load transactions", new ApiError(error), '@pyee:x')).toBe(
    expected,
  );
});
