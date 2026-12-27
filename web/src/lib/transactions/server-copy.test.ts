import { expect, test } from 'vitest';
import type { Transaction } from '#lib/api/generated/contract.ts';
import { leg, registerRow } from '#lib/testing/register.ts';
import { answerCopy, type CopyOrigin, KnownCopies } from './server-copy.ts';

test.each([
  ['known, saving', true, 'known', false, 'ignore'],
  ['foreign, saving, dirty', true, 'foreign', true, 'ignore'],
  ['foreign, saving, clean', true, 'foreign', false, 'ignore'],
  ['another transaction, clean', false, 'other', false, 'ignore'],
  ['another transaction, dirty', false, 'other', true, 'ignore'],
  ['known, clean', false, 'known', false, 'ignore'],
  ['known, dirty', false, 'known', true, 'ignore'],
  ['renamed, clean', false, 'renamed', false, 'adopt'],
  ['renamed, dirty', false, 'renamed', true, 'ignore'],
  ['foreign, clean', false, 'foreign', false, 'adopt'],
  ['foreign, dirty', false, 'foreign', true, 'mark_stale'],
] as const)('a copy that is %s', (_, saving, origin, dirty, answer) => {
  expect(answerCopy(saving, origin, dirty)).toBe(answer);
});

const OPENED: Transaction = registerRow({
  id: 't',
  description: 'opened',
  tags: [{ id: 'g', path: 'gift' }],
  postings: [leg('Bank', '-1'), leg('Food', '1')],
}).transaction;
const SAVED = { ...OPENED, description: 'saved' };

test.each<[string, Transaction, CopyOrigin]>([
  ['the first base', OPENED, 'known'],
  ['a later base', SAVED, 'known'],
  ['another id', { ...OPENED, id: 'u' }, 'other'],
  ['another description', { ...OPENED, description: "someone else's" }, 'foreign'],
  ['another status', { ...SAVED, reconciliation: 'Flagged' }, 'foreign'],
  ['a renamed tag', { ...SAVED, tags: [{ id: 'g', path: 'present' }] }, 'renamed'],
  [
    'a renamed account',
    {
      ...SAVED,
      postings: SAVED.postings.map((posting) => ({
        ...posting,
        account: { ...posting.account, name: 'Assets :: New' },
      })),
    },
    'renamed',
  ],
])('a copy with %s', (_, copy, origin) => {
  const known = new KnownCopies(OPENED);
  known.record(SAVED);
  expect(known.origin(copy)).toBe(origin);
});
