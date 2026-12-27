import { expect, test } from 'vitest';
import { parseInteger } from '#lib/integer.ts';

test.each([
  ['12', 12],
  ['-3', -3],
  ['007', 7],
  ['', null],
  [' 1', null],
  ['1.5', null],
  ['1e3', null],
  ['9007199254740993', null],
])('%j reads as %j', (text, expected) => {
  expect(parseInteger(text)).toBe(expected);
});
