import { expect, test } from 'vitest';
import { backupHref, historyHref } from './links.ts';

test.each([
  [historyHref('batch-0001', false), '/import?batch=batch-0001'],
  [historyHref('batch-0001', true), '/import?batch=batch-0001&discard=1'],
  [historyHref('Everyday & Bills', false), '/import?batch=Everyday%20%26%20Bills'],
  [historyHref('Caf\u{e9}', false), '/import?batch=Caf%C3%A9'],
  [backupHref('/backups/a b.sqlite'), '/settings?section=backup&backup=%2Fbackups%2Fa%20b.sqlite'],
  [
    backupHref('/backups/ledger_x/20261010-020000000.pre-discard.sqlite'),
    '/settings?section=backup&backup=%2Fbackups%2Fledger_x%2F20261010-020000000.pre-discard.sqlite',
  ],
])('%s', (href, expected) => {
  expect(href).toBe(expected);
});
