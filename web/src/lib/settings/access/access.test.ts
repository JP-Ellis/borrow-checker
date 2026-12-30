import { expect, it } from 'vitest';
import { token } from '#lib/testing/access.ts';
import { expiryText, lastUsedText } from './access.ts';

const NOW = new Date(2026, 11, 30, 12);
const at = (day: number, hour: number) => new Date(2026, 11, day, hour).toISOString();

it.each([
  ['login', '2027-01-29T12:00:00Z', 'ends after 30 days unused'],
  ['machine', '2027-12-30T12:00:00Z', 'expires 30 Dec 2027'],
  ['machine', '2027-09-05T12:00:00Z', 'expires 5 Sep 2027'],
  ['login', '2026-12-01T12:00:00Z', 'expired'],
  ['machine', '2026-12-01T12:00:00Z', 'expired'],
] as const)('a %s token that expires %s says "%s"', (kind, expires_at, text) => {
  expect(expiryText(token(kind, 'x', { expires_at }), NOW)).toBe(text);
});

it.each([
  [null, 'never used'],
  [at(30, 0), 'last used today'],
  [at(29, 23), 'last used yesterday'],
  [at(28, 23), 'last used 28 Dec 2026'],
])('a token last used at %s says "%s"', (last_used_at, text) => {
  expect(lastUsedText(token('machine', 'x', { last_used_at }), NOW)).toBe(text);
});
