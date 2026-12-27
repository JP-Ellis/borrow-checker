import { expect, test } from 'vitest';
import {
  ApiError,
  type BcError,
  type DiscardCounts,
  type DiscardDependant,
  type DiscardPreview,
} from '#lib/api/generated/contract.ts';
import { discardCounts } from '#lib/testing/import.ts';
import {
  afterPreviewDiscard,
  type Consequence,
  classify,
  confirmLabel,
  consequences,
  type DiscardFailure,
  type DiscardState,
  dependantText,
  isDiscarding,
  readyCounts,
  safetyLine,
  type Tense,
} from './discard.ts';

const risk = (text: string): Consequence => ({ warn: true, text });
const plain = (text: string): Consequence => ({ warn: false, text });

test.each<[string, Partial<DiscardCounts>, Tense, Consequence[]]>([
  [
    'some, zeros hidden',
    {
      removed_postings: 120,
      removed_transactions: 42,
      edited_postings: 2,
      flagged_postings: 1,
      other_batch_references_tombstoned: 3,
      detached_adopted: 1,
      removed_tags: 2,
      reverted_fields: 1,
    },
    'future',
    [
      risk('2 postings you edited will be lost.'),
      risk('1 posting in flagged transactions will be lost.'),
      plain('3 references from other batches will be left as tombstones.'),
      plain('1 adopted posting will be kept but detached from this import.'),
      plain('2 tags created by this import will be removed.'),
      plain('1 account field filled by this import will be cleared.'),
      plain('Removes 120 postings; 42 transactions are left empty and removed.'),
    ],
  ],
  [
    'the past tense',
    { removed_postings: 1, removed_transactions: 1, reconciled_postings: 1, kept_accounts: 2 },
    'past',
    [
      risk('1 posting in reconciled transactions was lost.'),
      plain('2 accounts created by this import were kept, since named elsewhere.'),
      plain('Removed 1 posting; 1 transaction was left empty and removed.'),
    ],
  ],
  [
    'every one',
    {
      removed_postings: 30,
      removed_transactions: 10,
      edited_postings: 1,
      reconciled_postings: 2,
      flagged_postings: 3,
      other_batch_references_removed: 4,
      other_batch_references_tombstoned: 5,
      detached_adopted: 6,
      freed_tombstones: 7,
      removed_tags: 8,
      kept_tags: 9,
      removed_accounts: 10,
      kept_accounts: 11,
      reverted_fields: 12,
      reverted_edits: 13,
      kept_edits: 14,
      kept_added_postings: 16,
      restored_transactions: 15,
    },
    'future',
    [
      risk('1 posting you edited will be lost.'),
      risk('2 postings in reconciled transactions will be lost.'),
      risk('3 postings in flagged transactions will be lost.'),
      plain('13 edits made by this import will be reverted.'),
      plain('14 edits made by this import will be kept, since changed.'),
      plain('16 postings added by this import to an edit since changed will be kept.'),
      plain('15 transactions deleted by this import will be restored.'),
      plain('4 references from other batches will be removed with their transactions.'),
      plain('5 references from other batches will be left as tombstones.'),
      plain('6 adopted postings will be kept but detached from this import.'),
      plain('7 tombstone slots will be freed.'),
      plain('8 tags created by this import will be removed.'),
      plain('9 tags created by this import will be kept, since applied elsewhere.'),
      plain('10 accounts created by this import will be removed.'),
      plain('11 accounts created by this import will be kept, since named elsewhere.'),
      plain('12 account fields filled by this import will be cleared.'),
      plain('Removes 30 postings; 10 transactions are left empty and removed.'),
    ],
  ],
])('consequences run in risk order: %s', (_, patch, tense, expected) => {
  expect(consequences(discardCounts(patch), tense)).toEqual(expected);
});

test.each<[keyof DiscardCounts, Tense, number, boolean, string]>([
  ['edited_postings', 'future', 2, true, '2 postings you edited will be lost.'],
  ['edited_postings', 'past', 1, true, '1 posting you edited was lost.'],
  ['reconciled_postings', 'future', 2, true, '2 postings in reconciled transactions will be lost.'],
  ['reconciled_postings', 'past', 1, true, '1 posting in reconciled transactions was lost.'],
  ['flagged_postings', 'future', 2, true, '2 postings in flagged transactions will be lost.'],
  ['flagged_postings', 'past', 1, true, '1 posting in flagged transactions was lost.'],
  [
    'other_batch_references_removed',
    'future',
    2,
    false,
    '2 references from other batches will be removed with their transactions.',
  ],
  [
    'other_batch_references_removed',
    'past',
    1,
    false,
    '1 reference from other batches was removed with their transactions.',
  ],
  [
    'other_batch_references_tombstoned',
    'future',
    2,
    false,
    '2 references from other batches will be left as tombstones.',
  ],
  [
    'other_batch_references_tombstoned',
    'past',
    1,
    false,
    '1 reference from other batches was left as tombstones.',
  ],
  [
    'detached_adopted',
    'future',
    2,
    false,
    '2 adopted postings will be kept but detached from this import.',
  ],
  [
    'detached_adopted',
    'past',
    1,
    false,
    '1 adopted posting was kept but detached from this import.',
  ],
  ['freed_tombstones', 'future', 2, false, '2 tombstone slots will be freed.'],
  ['freed_tombstones', 'past', 1, false, '1 tombstone slot was freed.'],
  ['removed_tags', 'future', 2, false, '2 tags created by this import will be removed.'],
  ['removed_tags', 'past', 1, false, '1 tag created by this import was removed.'],
  [
    'kept_tags',
    'future',
    2,
    false,
    '2 tags created by this import will be kept, since applied elsewhere.',
  ],
  [
    'kept_tags',
    'past',
    1,
    false,
    '1 tag created by this import was kept, since applied elsewhere.',
  ],
  ['removed_accounts', 'future', 2, false, '2 accounts created by this import will be removed.'],
  ['removed_accounts', 'past', 1, false, '1 account created by this import was removed.'],
  [
    'kept_accounts',
    'future',
    2,
    false,
    '2 accounts created by this import will be kept, since named elsewhere.',
  ],
  [
    'kept_accounts',
    'past',
    1,
    false,
    '1 account created by this import was kept, since named elsewhere.',
  ],
  [
    'reverted_fields',
    'future',
    2,
    false,
    '2 account fields filled by this import will be cleared.',
  ],
  ['reverted_fields', 'past', 1, false, '1 account field filled by this import was cleared.'],
  ['kept_edits', 'future', 2, false, '2 edits made by this import will be kept, since changed.'],
  ['kept_edits', 'past', 1, false, '1 edit made by this import was kept, since changed.'],
  [
    'kept_added_postings',
    'future',
    2,
    false,
    '2 postings added by this import to an edit since changed will be kept.',
  ],
  [
    'kept_added_postings',
    'past',
    1,
    false,
    '1 posting added by this import to an edit since changed was kept.',
  ],
])('%s in the %s tense, counted %i', (count, tense, n, warn, text) => {
  const lines = consequences(discardCounts({ [count]: n }), tense);
  expect(lines[0]).toEqual({ warn, text });
  expect(lines).toHaveLength(2);
});

test.each<[string, Partial<DiscardCounts>, Tense, Consequence[], string]>([
  [
    'edits only',
    { reverted_edits: 2, restored_transactions: 1 },
    'future',
    [
      plain('2 edits made by this import will be reverted.'),
      plain('1 transaction deleted by this import will be restored.'),
    ],
    'Discard: revert 2 edits, restore 1 transaction',
  ],
  [
    'edits, past',
    { reverted_edits: 1 },
    'past',
    [plain('1 edit made by this import was reverted.')],
    'Discard: revert 1 edit',
  ],
  [
    'edits and removals',
    {
      removed_postings: 3,
      removed_transactions: 1,
      reverted_edits: 1,
      restored_transactions: 2,
    },
    'future',
    [
      plain('1 edit made by this import will be reverted.'),
      plain('2 transactions deleted by this import will be restored.'),
      plain('Removes 3 postings; 1 transaction is left empty and removed.'),
    ],
    'Discard: remove 3 postings, revert 1 edit, restore 2 transactions',
  ],
  [
    'only kept',
    { kept_edits: 1 },
    'future',
    [
      plain('1 edit made by this import will be kept, since changed.'),
      plain('Removes 0 postings.'),
    ],
    'Discard: remove 0 postings',
  ],
])('discarding an apply states its edits: %s', (_, patch, tense, expected, label) => {
  const counts = discardCounts(patch);
  expect(consequences(counts, tense)).toEqual(expected);
  expect(confirmLabel(counts)).toBe(label);
});

const DEPENDANT: DiscardDependant = {
  batch_id: 'batch-0002',
  importer: 'csv',
  started_at: '2026-10-11T09:30:00Z',
  postings: 3,
  transactions: 2,
  edited: 0,
};

test.each([
  [3, 2, 0, '3 postings on 2 transactions'],
  [0, 0, 1, '1 transaction edited or deleted'],
  [0, 0, 2, '2 transactions edited or deleted'],
  [2, 1, 3, '2 postings on 1 transaction; 3 transactions edited or deleted'],
])('a dependant with counts %i, %i, %i built %s', (postings, transactions, edited, built) => {
  const text = dependantText({ ...DEPENDANT, postings, transactions, edited }, 'UTC');
  expect(text).toBe(`csv batch from 2026-10-11 09:30: ${built}`);
});

test.each([
  [4, 4, 'Discard: remove 4 postings'],
  [3, 0, 'Discard: remove 3 postings'],
  [7, 2, 'Discard: remove 7 postings'],
  [1, 1, 'Discard: remove 1 posting'],
])(
  '%i postings and %i transactions confirm as %s',
  (removed_postings, removed_transactions, label) => {
    expect(confirmLabel(discardCounts({ removed_postings, removed_transactions }))).toBe(label);
  },
);

test.each<[Tense, number, number, string]>([
  ['future', 4, 4, 'Removes 4 postings; 4 transactions are left empty and removed.'],
  ['past', 4, 4, 'Removed 4 postings; 4 transactions were left empty and removed.'],
  ['future', 3, 0, 'Removes 3 postings.'],
  ['past', 3, 0, 'Removed 3 postings.'],
  ['future', 7, 2, 'Removes 7 postings; 2 transactions are left empty and removed.'],
  ['past', 7, 2, 'Removed 7 postings; 2 transactions were left empty and removed.'],
  ['future', 1, 1, 'Removes 1 posting; 1 transaction is left empty and removed.'],
  ['past', 1, 1, 'Removed 1 posting; 1 transaction was left empty and removed.'],
  ['future', 5, 1, 'Removes 5 postings; 1 transaction is left empty and removed.'],
])(
  'the removal line leads with postings: %s, %i and %i',
  (tense, removed_postings, removed_transactions, text) => {
    const counts = discardCounts({ removed_postings, removed_transactions });
    expect(consequences(counts, tense)).toEqual([plain(text)]);
  },
);

test.each([
  [
    true,
    false,
    'A snapshot is taken first. Discard has no undo; restoring the snapshot is the way back.',
  ],
  [
    false,
    true,
    'No snapshot will be taken (`backup.auto-pre-discard` is off). This cannot be reversed.',
  ],
])('with a snapshot planned: %s, the safety line warns: %s', (planned, warn, text) => {
  expect(safetyLine(planned)).toEqual({ warn, text });
});

const COUNTS = discardCounts({ removed_postings: 4 });

test.each<[string, DiscardPreview | ApiError, DiscardState, DiscardCounts | null]>([
  [
    'ready',
    { kind: 'ready', counts: COUNTS, snapshot_planned: true },
    { kind: 'ready', counts: COUNTS, snapshot_planned: true },
    COUNTS,
  ],
  [
    'blocked',
    { kind: 'blocked', dependants: [DEPENDANT] },
    { kind: 'blocked', dependants: [DEPENDANT] },
    null,
  ],
  [
    'a failure',
    new ApiError({ kind: 'not_found', detail: 'batch-0009' }),
    { kind: 'error', message: 'not found: batch-0009' },
    null,
  ],
])('a discard preview leads to its state and counts: %s', (_, outcome, state, counts) => {
  expect(afterPreviewDiscard(outcome)).toEqual(state);
  expect(readyCounts(state)).toEqual(counts);
});

test('a loading preview has no counts to confirm', () => {
  expect(readyCounts({ kind: 'loading' })).toBeNull();
});

test.each([
  ['batch-0001', 'batch-0001', true],
  ['batch-0002', 'batch-0001', false],
  [null, 'batch-0001', false],
])('with %s in flight, %s is locked: %s', (discarding, id, expected) => {
  expect(isDiscarding(discarding, id)).toBe(expected);
});

const CONFLICT: BcError = { kind: 'conflict', detail: 'later batches own legs' };

test.each<[BcError, boolean, DiscardFailure]>([
  [CONFLICT, false, { kind: 'blocked' }],
  [{ kind: 'validation', detail: 'already been discarded' }, true, { kind: 'already_discarded' }],
  [CONFLICT, true, { kind: 'already_discarded' }],
  [
    { kind: 'internal', detail: 'disk full' },
    false,
    { kind: 'other', message: 'internal error: disk full' },
  ],
])('failure %j with the batch now discarded: %s', (error, nowDiscarded, expected) => {
  expect(classify(new ApiError(error), nowDiscarded)).toEqual(expected);
});
