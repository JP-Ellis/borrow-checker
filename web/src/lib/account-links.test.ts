import { expect, test } from 'vitest';
import {
  type AccountEntry,
  entryFromQuery,
  focusAccountHref,
  newAccountHref,
} from './account-links.ts';

test.each([
  [newAccountHref('Asset', 'acct 1'), '/settings?section=accounts&new=asset&parent=acct%201'],
  [focusAccountHref('a/b'), '/settings?section=accounts&focus=a%2Fb'],
])('an id is escaped in %s', (href, expected) => {
  expect(href).toBe(expected);
});

test.each<[string, AccountEntry | null]>([
  ['', null],
  ['new=expense&parent=p1', { draft: { type: 'Expense', parent: 'p1' }, focus: null }],
  ['new=Expense&parent=', { draft: { type: null, parent: null }, focus: null }],
  ['new=', { draft: { type: null, parent: null }, focus: null }],
  ['parent=p1&focus=a1', { draft: null, focus: 'a1' }],
  ['focus=', null],
])('?%s asks for %o', (query, expected) => {
  expect(entryFromQuery(new URLSearchParams(query))).toEqual(expected);
});
