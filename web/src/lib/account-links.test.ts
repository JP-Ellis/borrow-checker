import { expect, test } from 'vitest';
import { focusAccountHref, newAccountHref } from './account-links.ts';

test.each([
  [newAccountHref('Asset', 'acct 1'), '/settings?section=accounts&new=asset&parent=acct%201'],
  [focusAccountHref('a/b'), '/settings?section=accounts&focus=a%2Fb'],
])('an id is escaped in %s', (href, expected) => {
  expect(href).toBe(expected);
});
