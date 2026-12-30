import { expect, it } from 'vitest';
import { sectionFromQuery } from './sections.ts';

it.each([
  ['general', 'general'],
  ['currencies', 'currencies'],
  ['accounts', 'accounts'],
  ['backup', 'backup'],
  ['transfers', 'transfers'],
  ['access', 'access'],
  ['Backup', 'general'],
  ['', 'general'],
  [null, 'general'],
])('?section=%s opens %s', (value, expected) => {
  expect(sectionFromQuery(value)).toBe(expected);
});
