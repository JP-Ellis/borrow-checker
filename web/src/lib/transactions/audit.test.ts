import { expect, test } from 'vitest';
import type { AuditEntry } from '#lib/api/generated/contract.ts';
import { auditRows } from './audit.ts';

const at = (time: string, kind = 'user', message = 'm'): AuditEntry => ({ time, kind, message });

test.each([
  ['the same instant', ['2026-01-02T03:04:05Z', '2026-01-02T03:04:05Z'], [true, false]],
  ['another instant', ['2026-01-02T03:04:05Z', '2026-01-02T03:14:05Z'], [true, true]],
  ['another second of the minute', ['2026-01-02T03:04:05Z', '2026-01-02T03:04:06Z'], [true, true]],
])('a row after %s', (_, times, labelled) => {
  const rows = auditRows(times.map((time) => at(time)));
  expect(rows.map(({ time }) => time !== null)).toEqual(labelled);
});

test('a row has a clock time, its kind and its message', () => {
  // Built from local parts, so it reads the same in every zone.
  const time = new Date(2026, 0, 2, 3, 4, 5).toISOString();
  expect(auditRows([at(time, 'import', 'commbank')])).toEqual([
    { time: '03:04', kind: 'import', message: 'commbank' },
  ]);
});
