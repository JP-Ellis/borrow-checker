import { expect, it } from 'vitest';
import { BACKUP_SETTINGS, backup } from '#lib/testing/backup.ts';
import {
  formatSize,
  isDirty,
  isHighlighted,
  isMissing,
  readSettings,
  type SettingsText,
  settingsText,
} from './backup.ts';

it.each([
  [0, '0 B'],
  [512, '512 B'],
  [1023, '1023 B'],
  [1024, '1.0 KB'],
  [1536, '1.5 KB'],
  [1_258_291, '1.2 MB'],
  [1024 ** 2, '1.0 MB'],
  [1024 ** 3, '1.0 GB'],
])('%i bytes read as %s', (bytes, expected) => {
  expect(formatSize(bytes)).toBe(expected);
});

const LISTED = backup('pre-discard', '1');

it.each<[string, string | null, { highlighted: boolean; missing: boolean }]>([
  ['no link', null, { highlighted: false, missing: false }],
  ['an empty link', '', { highlighted: false, missing: false }],
  ['the path', LISTED.path, { highlighted: true, missing: false }],
  [
    'the file in another spelling of the directory',
    `/home/u${LISTED.path}`,
    { highlighted: true, missing: false },
  ],
  ['another file', backup('pre-discard', '2').path, { highlighted: false, missing: true }],
])('a backup listed against %s', (_, wanted, { highlighted, missing }) => {
  expect(isHighlighted(LISTED, wanted)).toBe(highlighted);
  expect(isMissing(wanted, [LISTED])).toBe(missing);
});

it('any linked backup is missing from an empty list', () => {
  expect(isMissing('1.pre-discard.sqlite', [])).toBe(true);
});

it.each<[string, Partial<SettingsText>, object | null, boolean]>([
  ['nothing', {}, {}, false],
  ['the same limit in other digits', { retainCount: ' 05 ' }, {}, false],
  ['another count', { retainCount: '3' }, { retain_count: 3 }, true],
  ['a blank count', { retainCount: '' }, { retain_count: null }, true],
  ['a count of days', { retainDays: '30' }, { retain_days: 30 }, true],
  ['a directory', { dir: '/mnt/b' }, { dir: '/mnt/b' }, true],
  ['a blank directory', { dir: '  ' }, {}, false],
  ['no snapshot', { autoPreMigration: false }, { auto_pre_migration: false }, true],
  ['a fraction', { retainCount: '1.5' }, null, true],
  ['a negative limit', { retainDays: '-1' }, null, true],
  ['a limit past u32', { retainCount: '4294967296' }, null, true],
])('typing %s', (_, typed, expected, dirty) => {
  const text = { ...settingsText(BACKUP_SETTINGS), ...typed };
  expect(readSettings(text)).toEqual(expected && { ...BACKUP_SETTINGS, ...expected });
  expect(isDirty(BACKUP_SETTINGS, text)).toBe(dirty);
});
