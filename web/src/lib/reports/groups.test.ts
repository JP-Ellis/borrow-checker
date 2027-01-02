import { expect, test } from 'vitest';
import type { ReportGroup, ReportItem } from '#lib/api/generated/contract.ts';
import { transactionBlocks } from '#lib/testing/reports.ts';
import { itemRows, startsOpen } from './groups.ts';

const [ALEX, SAM] = transactionBlocks().flatMap(({ groups }) => groups) as [
  ReportGroup,
  ReportGroup,
];
const [HAIRCUT, CINEMA] = ALEX.items as [ReportItem, ReportItem];

test.each([
  ['no group', [], []],
  ['one group', [ALEX], ['Alex']],
  ['two groups', [ALEX, SAM], []],
])('what starts open in a block of %s', (_, groups, open) => {
  expect(startsOpen(groups)).toEqual(open);
});

test('a transaction listed twice has two keys, which do not depend on its neighbours', () => {
  const keys = (...items: ReportItem[]) => itemRows({ ...ALEX, items }).map(({ key }) => key);

  const [, first, second] = keys(HAIRCUT, CINEMA, CINEMA);
  expect(first).not.toBe(second);
  expect(keys(CINEMA, CINEMA)).toEqual([first, second]);
});
