import { expect, test } from 'vitest';
import {
  ApiError,
  type BalanceCheckStatusInfo,
  type BcError,
  type CommitResult,
  type DeclaredAccountInfo,
  type DiagnosticInfo,
  type ImportPreview,
  type ImportProfiles,
  type LegFateInfo,
  type PreviewResult,
  type RowFateInfo,
  type Warning,
} from '#lib/api/generated/contract.ts';
import { importResult, leg, preview, row } from '#lib/testing/import.ts';
import {
  accountCreateCommand,
  afterCommit,
  afterPreview,
  autoStartTarget,
  balanceCheckLine,
  blockReason,
  commitLabel,
  countsLine,
  DEFAULT_FILTER,
  declaredLine,
  diagnosticText,
  FATE_KINDS,
  type FateKind,
  failedSources,
  failureText,
  fateCounts,
  fateOwner,
  fatePill,
  isBusy,
  legReleaseTarget,
  legSkipNote,
  legsSkipped,
  mayHaveWritten,
  type OwnerTarget,
  otherCauses,
  ownerTarget,
  PAGE,
  type RunState,
  rejectedLine,
  releaseErrorText,
  rowDiagnosticText,
  rowReleaseTarget,
  skipWarning,
  summaryLine,
  type Tone,
  toggled,
  visibleRows,
  wouldWrite,
} from './model.ts';

const NOT_FOUND = new ApiError({ kind: 'not_found', detail: 'profile everyday' });

// MARK: Profiles

function listing(documents_root_set: boolean): ImportProfiles {
  const created_at = '2026-01-05T09:00:00Z';
  const everyday = {
    id: 'profile_1',
    created_at,
    name: 'Everyday & Bills',
    importer: 'csv',
    installed: true,
    config_text: '',
  };
  const card = {
    id: 'profile_2',
    created_at,
    name: 'card',
    importer: 'ofx',
    installed: false,
    config_text: '',
  };
  return { documents_root_set, profiles: [everyday, card] };
}

test.each<[boolean, number, string | null]>([
  [true, 0, null],
  [true, 1, 'importer `ofx` not installed'],
  [false, 0, 'import.documents-root is not set'],
  [false, 1, 'import.documents-root is not set'],
])('with a documents root: %s, profile %i is blocked by: %s', (rootSet, index, expected) => {
  const reasons = listing(rootSet).profiles.map((profile) => blockReason(profile, rootSet));
  expect(reasons[index]).toBe(expected);
});

test.each<[boolean, string | null, string | null]>([
  [true, 'Everyday & Bills', 'Everyday & Bills'],
  [true, 'card', null],
  [true, 'missing', null],
  [true, null, null],
  [false, 'Everyday & Bills', null],
])('with a documents root: %s, ?profile=%s previews %s', (rootSet, wanted, expected) => {
  expect(autoStartTarget(wanted, listing(rootSet))).toBe(expected);
});

// MARK: Run state

test.each<[RunState, boolean, boolean]>([
  [{ kind: 'idle' }, false, false],
  [{ kind: 'previewing' }, true, false],
  [{ kind: 'committing', preview: preview() }, true, false],
  [{ kind: 'releasing', preview: preview() }, true, false],
  [{ kind: 'error', message: 'not found: profile everyday' }, false, true],
])('state %j is busy: %s, and may have written: %s', (state, busy, written) => {
  expect(isBusy(state)).toBe(busy);
  expect(mayHaveWritten(state)).toBe(written);
});

const READY: PreviewResult = { kind: 'ready', ...preview({ new_transactions: 2 }) };
const FAILED: PreviewResult = {
  kind: 'failed',
  stage: { kind: 'importer' },
  message: 'no column named Amount',
  error: null,
  batch_id: null,
};

test.each<[string, PreviewResult | ApiError, RunState]>([
  ['ready', READY, { kind: 'previewed', preview: READY as ImportPreview, changed: false }],
  ['failed', FAILED, { kind: 'failed', failure: FAILED }],
  ['an error', NOT_FOUND, { kind: 'error', message: 'not found: profile everyday' }],
])('a preview leads to its state: %s', (_, outcome, expected) => {
  expect(afterPreview(outcome)).toEqual(expected);
});

test.each([
  ['importer', 'Import failed at the importer stage: boom'],
  ['unknown_importer', 'Import failed at the unknown-importer stage: boom'],
  ['engine', 'Import failed at the engine stage: boom'],
  ['source_changed', 'Import failed at the source-changed stage: boom'],
] as const)('a failure at %s names its stage', (kind, expected) => {
  expect(failureText({ stage: { kind }, message: 'boom', error: null, batch_id: null })).toBe(
    expected,
  );
});

const WARNINGS: Warning[] = [
  {
    kind: 'posting_into_archived_account',
    account_id: 'acct-food',
    message: 'Expenses:Food is archived',
    amounts: [],
  },
];
const IMPORTED: CommitResult = { kind: 'imported', ...importResult({ new_transactions: 4 }) };
const CHANGED: CommitResult = { kind: 'changed', ...preview({ new_transactions: 4 }) };
const failedAt = (batch_id: string | null): CommitResult => ({
  kind: 'failed',
  stage: { kind: 'engine' },
  message: 'disk full',
  error: { kind: 'internal', detail: 'disk full' },
  batch_id,
});

test.each<[string, CommitResult, RunState, boolean]>([
  ['imported', IMPORTED, { kind: 'done', result: IMPORTED as never, warnings: WARNINGS }, true],
  ['changed', CHANGED, { kind: 'previewed', preview: CHANGED as never, changed: true }, false],
  [
    'failed after writing',
    failedAt('batch-0001'),
    { kind: 'failed', failure: failedAt('batch-0001') as never },
    true,
  ],
  [
    'failed before writing',
    failedAt(null),
    { kind: 'failed', failure: failedAt(null) as never },
    false,
  ],
])('a commit leads to its state, and may have written: %s', (_, value, state, written) => {
  const next = afterCommit({ value, warnings: WARNINGS });
  expect(next).toEqual(state);
  expect(mayHaveWritten(next)).toBe(written);
});

test.each<[BcError, string]>([
  [{ kind: 'internal', detail: 'connection reset' }, 'internal error: connection reset'],
  [
    { kind: 'validation', detail: 'malformed fingerprint' },
    'validation error: malformed fingerprint',
  ],
])('a commit whose call failed with %j may have written', (error, message) => {
  const state = afterCommit(new ApiError(error));
  expect(state).toEqual({ kind: 'error', message });
  expect(mayHaveWritten(state)).toBe(true);
});

test('a failed release names the action', () => {
  const error = new ApiError({ kind: 'not_found', detail: 'transaction tx-1' });
  expect(releaseErrorText(error)).toBe('Could not allow re-import: not found: transaction tx-1');
});

// MARK: Counts

const OPEN: DeclaredAccountInfo = {
  account: 'Expenses:Snacks',
  kind: { kind: 'open' },
  date: '2026-01-01',
};
const CLOSE: DeclaredAccountInfo = {
  account: 'Assets:Bank:Savings',
  kind: { kind: 'close' },
  date: '2026-01-31',
};

test.each<[Partial<ImportPreview>, string]>([
  [
    { new_transactions: 42, attached_postings: 3, already_imported: 118, skipped_postings: 7 },
    '42 new · 3 attach legs · 118 already imported · 7 legs skipped',
  ],
  [{ new_transactions: 1, attached_postings: 1 }, '1 new · 1 attach leg'],
  [{ already_imported: 4 }, 'Nothing to import · 4 already imported'],
  [{ skipped_postings: 1 }, 'Nothing to import · 1 leg skipped'],
  [
    { already_imported: 1, skipped_rejected: 2 },
    'Nothing to import · 1 already imported · 2 rejected legs skipped',
  ],
  [{}, 'Nothing to import'],
  [{ declared: [OPEN, CLOSE] }, '2 account declarations'],
  [{ new_transactions: 3, declared: [CLOSE] }, '3 new · 1 account declaration'],
])('preview %j sums up as %s', (patch, expected) => {
  expect(summaryLine(preview(patch))).toBe(expected);
});

test.each<[Partial<ImportPreview>, boolean]>([
  [{ declared: [CLOSE] }, true],
  [{ would_create_accounts: ['Expenses:Snacks'] }, true],
  [{ new_transactions: 2 }, true],
  [{ attached_postings: 1 }, true],
  [{ new_transactions: 2, declared: [OPEN] }, true],
  [{ already_imported: 5, skipped_postings: 1 }, false],
])('committing %j would write: %s', (patch, expected) => {
  expect(wouldWrite(preview(patch))).toBe(expected);
});

test.each<[Partial<ImportPreview>, string | null]>([
  [{ new_transactions: 42, attached_postings: 3 }, 'Commit: 42 new, 3 attached'],
  [{ new_transactions: 1 }, 'Commit: 1 new'],
  [{ attached_postings: 2 }, 'Commit: 2 attached'],
  [{ already_imported: 9 }, null],
  [{}, null],
  [
    { would_create_accounts: ['Expenses', 'Expenses:Snacks'], declared: [OPEN, CLOSE] },
    'Commit: apply 2 account declarations',
  ],
  [{ declared: [CLOSE] }, 'Commit: apply 1 account declaration'],
  [{ new_transactions: 4, declared: [CLOSE] }, 'Commit: 4 new'],
  [{ would_create_accounts: ['Expenses:Snacks'] }, 'Commit: create 1 account'],
])('preview %j commits as %s', (patch, expected) => {
  expect(commitLabel(preview(patch))).toBe(expected);
});

test.each<[Partial<ImportPreview>, string | null]>([
  [
    {
      skipped_postings: 7,
      skips_by_cause: [
        { cause: 'unresolved account', postings: 5 },
        { cause: 'unregistered commodity', postings: 2 },
      ],
    },
    '7 legs will be skipped: 5 unresolved account, 2 unregistered commodity.',
  ],
  [{ skipped_postings: 1 }, '1 leg will be skipped.'],
  [{}, null],
])('preview %j warns: %s', (patch, expected) => {
  expect(skipWarning(preview(patch))).toBe(expected);
});

test.each([
  [42, 3, 0, 7, '42 new · 3 attached · 7 skipped'],
  [4, 0, 0, 0, '4 new'],
  [0, 0, 2, 0, '2 account declarations'],
  [1, 0, 1, 0, '1 new · 1 account declaration'],
  [0, 0, 0, 0, 'nothing written'],
])('counts %i, %i, %i, %i read %s', (created, attached, declared, skipped, expected) => {
  expect(countsLine({ created, attached, declared, skipped })).toBe(expected);
});

test.each([
  [0, null],
  [1, '1 rejected leg skipped (deleted earlier)'],
  [3, '3 rejected legs skipped (deleted earlier)'],
])('%i rejected legs read %s', (n, expected) => {
  expect(rejectedLine(n)).toBe(expected);
});

test.each([
  [1, '1 leg skipped'],
  [3, '3 legs skipped'],
])('%i skipped reads %s', (n, expected) => {
  expect(legsSkipped(n)).toBe(expected);
});

// MARK: Blockers and declarations

test.each([
  ['Assets:Bank:Checking', 'borrow-checker account create Assets:Bank:Checking'],
  ['Assets:Import Test:Checking', "borrow-checker account create 'Assets:Import Test:Checking'"],
  ["Expenses:Cafe's", String.raw`borrow-checker account create 'Expenses:Cafe'\''s'`],
])('%s is created by %s', (path, expected) => {
  expect(accountCreateCommand(path)).toBe(expected);
});

test('only the sources that failed are listed', () => {
  const failed = failedSources([
    { source: '2026-02.csv', status: { kind: 'parsed', directives: 4 } },
    { source: '2026-03.csv', status: { kind: 'failed', reason: 'no header row' } },
  ]);
  expect(failed).toEqual([{ source: '2026-03.csv', reason: 'no header row' }]);
});

test('the causes with their own blocker lists are left out of the others', () => {
  const residual = { cause: 'ambiguous residual', postings: 1 };
  const others = otherCauses([
    { cause: 'unresolved account', postings: 5 },
    { cause: 'unregistered commodity', postings: 2 },
    residual,
  ]);
  expect(others).toEqual([residual]);
});

test.each([
  [OPEN, 'Opens Expenses:Snacks on 2026-01-01'],
  [CLOSE, 'Closes Assets:Bank:Savings on 2026-01-31'],
])('declaration %j reads %s', (declared, expected) => {
  expect(declaredLine(declared)).toBe(expected);
});

test.each<[BalanceCheckStatusInfo, string | null]>([
  [{ kind: 'agreed' }, 'agrees with source 2026-01-03..2026-01-31.'],
  [{ kind: 'unchecked', reason: 'missing_account' }, 'not checked: account does not exist.'],
  [{ kind: 'unchecked', reason: 'unknown_commodity' }, 'not checked: commodity is not registered.'],
  [{ kind: 'unchecked', reason: 'overflow' }, 'not checked: amounts too large to compare.'],
  [{ kind: 'unchecked', reason: 'ledger_unreadable' }, 'not checked: ledger could not be read.'],
  [{ kind: 'differs' }, null],
])('balance check %j reads %s', (status, expected) => {
  const line = balanceCheckLine({
    account: 'Assets:Bank',
    commodity: 'AUD',
    from: '2026-01-03',
    to: '2026-01-31',
    status,
  });
  expect(line).toBe(expected && `Balance check: Assets:Bank AUD ${expected}`);
});

test.each<[DiagnosticInfo, string, string]>([
  [
    { location: 'statement.csv header', cause: 'ignored column', detail: 'Balance is not mapped' },
    'statement.csv header: ignored column: Balance is not mapped',
    'ignored column: Balance is not mapped',
  ],
  [
    { location: '', cause: 'ignored declaration', detail: 'open Assets:Cash' },
    'ignored declaration: open Assets:Cash',
    'ignored declaration: open Assets:Cash',
  ],
])('diagnostic %j reads %s, and under its row %s', (diagnostic, alone, underRow) => {
  expect(diagnosticText(diagnostic)).toBe(alone);
  expect(rowDiagnosticText(diagnostic)).toBe(underRow);
});

// MARK: Fates

const ALREADY: RowFateInfo = { kind: 'already_imported', owner: 'tx-1' };
const CONFLICT: RowFateInfo = { kind: 'conflict', owners: ['tx-1', 'tx-2'] };
const SKIPPED: RowFateInfo & LegFateInfo = { kind: 'skipped', cause: 'unresolved account' };

test.each<[RowFateInfo, string, Tone, string | null, string | null]>([
  [{ kind: 'create' }, 'create', 'good', null, null],
  [{ kind: 'attach', owner: 'tx-1' }, 'attach', 'good', 'tx-1', null],
  [{ kind: 'already_imported', owner: 'tx-2' }, 'already imported', 'muted', 'tx-2', null],
  [CONFLICT, 'conflict: 2 owners', 'bad', null, null],
  [SKIPPED, 'skipped: unresolved account', 'warn', null, null],
  [{ kind: 'rejected', deleted: 'tx-3' }, 'rejected', 'muted', null, 'tx-3'],
])(
  'fate %j has pill %s in %s, owner %s and release target %s',
  (fate, label, tone, owner, target) => {
    expect(fatePill(fate)).toEqual({ label, tone });
    expect(fateOwner(fate)).toBe(owner);
    expect(rowReleaseTarget(fate)).toBe(target);
  },
);

test('the default filter hides the settled fates, and a toggle flips one', () => {
  expect(FATE_KINDS.filter((kind) => DEFAULT_FILTER.has(kind))).toEqual([
    'create',
    'attach',
    'conflict',
    'skipped',
  ]);
  const filter = toggled(toggled(DEFAULT_FILTER, 'already_imported'), 'create');
  expect([filter.has('already_imported'), filter.has('create')]).toEqual([true, false]);
});

/** 250 created rows, then one already imported. */
const MANY = [...Array.from({ length: 250 }, () => row({ kind: 'create' })), row(ALREADY)];

/** Rows of every kind, some with a leg that a second chip reveals. */
const skippedLeg = { legs: [leg({ fate: SKIPPED })] };
const MIXED = [
  row({ kind: 'create' }),
  row({ kind: 'create' }, skippedLeg),
  row(ALREADY),
  row(ALREADY, skippedLeg),
  row(SKIPPED),
  row(CONFLICT),
  row({ kind: 'rejected', deleted: 'tx-3' }),
  row(ALREADY, { legs: [leg({ fate: { kind: 'rejected' } })] }),
];

test.each([
  ['one chip per row', MANY, [250, 0, 1, 0, 0, 0]],
  ['rows under a second chip', MIXED, [2, 0, 3, 1, 3, 2]],
])('chip counts, in chip order: %s', (_, rows, expected) => {
  expect(fateCounts(rows)).toEqual(FATE_KINDS.map((kind, i) => [kind, expected[i]]));
});

test.each<[boolean, number, number, number, number]>([
  [false, PAGE, 200, 50, 199],
  [false, 400, 250, 0, 249],
  [true, 400, 251, 0, 250],
])('settled rows shown: %s, at most %i', (showAlready, limit, shown, remaining, last) => {
  const filter = showAlready ? toggled(DEFAULT_FILTER, 'already_imported') : DEFAULT_FILTER;
  const visible = visibleRows(MANY, filter, limit);
  expect(visible.shown).toHaveLength(shown);
  expect(visible.shown.at(-1)?.[0]).toBe(last);
  expect(visible.remaining).toBe(remaining);
});

test.each<[readonly FateKind[], number[]]>([
  [[...DEFAULT_FILTER], [0, 1, 3, 4, 5]],
  [FATE_KINDS, [0, 1, 2, 3, 4, 5, 6, 7]],
  [['skipped'], [1, 3, 4]],
  [['rejected'], [6, 7]],
  [['create'], [0, 1]],
  [[], []],
])('chips %j reveal rows %j', (enabled, expected) => {
  const { shown } = visibleRows(MIXED, new Set(enabled), PAGE);
  expect(shown.map(([index]) => index)).toEqual(expected);
});

test.each<[LegFateInfo, string | null]>([
  [{ kind: 'new' }, null],
  [{ kind: 'stored' }, null],
  [{ kind: 'skipped', cause: 'blank commodity code' }, 'skipped: blank commodity code'],
  [{ kind: 'rejected' }, 'rejected'],
])('a leg with fate %j is struck out with %s', (fate, expected) => {
  expect(legSkipNote(fate)).toBe(expected);
});

test.each<[LegFateInfo['kind'], string | null, string | null]>([
  ['rejected', 'source_ref_1', 'source_ref_1'],
  ['rejected', null, null],
  ['stored', 'source_ref_1', null],
])('a %s leg with tombstone %s releases %s', (kind, tombstone, expected) => {
  const fate = { kind } as LegFateInfo;
  expect(legReleaseTarget(leg({ fate, tombstone }))).toBe(expected);
});

test.each<[string | undefined | ApiError, OwnerTarget]>([
  ['acc-1', { kind: 'register', href: '/accounts/acc-1' }],
  [undefined, { kind: 'not_found' }],
  [
    new ApiError({ kind: 'not_found', detail: 'transaction tx-1' }),
    { kind: 'failed', message: 'not found: transaction tx-1' },
  ],
])('owner lookup %s leads to %j', (account, expected) => {
  expect(ownerTarget(account)).toEqual(expected);
});
