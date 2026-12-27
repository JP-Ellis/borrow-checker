import { expect, test } from 'vitest';
import type { BatchState, ImportBatchInfo } from '#lib/api/generated/contract.ts';
import { batch } from '#lib/testing/import.ts';
import {
  armRequested,
  batchName,
  detailLines,
  INCOMPLETE_TEXT,
  isDiscarded,
  outcomeText,
  shortTimestamp,
  shouldScroll,
  statePill,
} from './history.ts';

test.each<[BatchState['kind'], string, boolean]>([
  ['complete', 'good', false],
  ['incomplete', 'warn', false],
  ['discarded', 'muted', true],
])('a %s batch has a %s pill', (kind, tone, discarded) => {
  expect(statePill({ kind })).toEqual({ label: kind, tone });
  expect(isDiscarded(batch({ state: { kind } }))).toBe(discarded);
});

test.each<[string | null, string]>([
  ['everyday', 'everyday'],
  [null, 'csv'],
])('a batch of profile %s is named %s', (profile, name) => {
  expect(batchName(batch({ profile }))).toBe(name);
});

test.each<[string, Partial<ImportBatchInfo>, string]>([
  ['complete', {}, '42 new · 3 attached · 7 skipped'],
  [
    'incomplete',
    { state: { kind: 'incomplete' }, counts: null, finished_at: null },
    INCOMPLETE_TEXT,
  ],
  ['discarded', { state: { kind: 'discarded' } }, '42 new · 3 attached · 7 skipped'],
  [
    'discarded without counts',
    { state: { kind: 'discarded' }, counts: null },
    'no counts recorded',
  ],
])('the outcome of a batch: %s', (_, patch, expected) => {
  expect(outcomeText(batch(patch))).toBe(expected);
});

test.each([
  ['2026-10-10T01:02:03Z', 'UTC', '2026-10-10 01:02'],
  ['2026-10-10T00:02:03.123456789Z', 'UTC', '2026-10-10 00:02'],
  ['2026-12-31T23:30:00Z', 'Australia/Sydney', '2027-01-01 10:30'],
  ['not a timestamp', 'UTC', 'not a timestamp'],
])('%s in %s reads %s', (raw, timeZone, expected) => {
  expect(shortTimestamp(raw, timeZone)).toBe(expected);
});

test.each<[string, Partial<ImportBatchInfo>, string[]]>([
  [
    'finished',
    {},
    [
      'Started 2026-10-10 01:00',
      'Finished 2026-10-10 01:00',
      '42 new transactions',
      '3 attached postings',
      '7 skipped postings',
    ],
  ],
  [
    'unfinished',
    { finished_at: null, counts: null, state: { kind: 'incomplete' } },
    ['Started 2026-10-10 01:00', 'Never finished', 'No counts recorded'],
  ],
])('the details of a batch: %s', (_, patch, expected) => {
  expect(detailLines(batch(patch), 'UTC')).toEqual(expected);
});

test.each([
  ['1', true],
  ['0', false],
  [null, false],
])('?discard=%s arms: %s', (value, expected) => {
  expect(armRequested(value)).toBe(expected);
});

test.each([
  [null, 'batch-0001', true],
  ['batch-0002', 'batch-0001', true],
  ['batch-0001', 'batch-0001', false],
])('after scrolling to %s, %s scrolls: %s', (last, id, expected) => {
  expect(shouldScroll(last, id)).toBe(expected);
});
