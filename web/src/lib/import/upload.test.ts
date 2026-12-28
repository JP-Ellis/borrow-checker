import { expect, test } from 'vitest';
import { ApiError, type BcError, MAX_BODY_MIB } from '#lib/api/generated/contract.ts';
import {
  afterUpload,
  closedPageToast,
  type FileStatus,
  type FileUpload,
  isOnServer,
  sizeProblem,
  statusDetail,
  uploadLine,
} from './upload.ts';

const LIMIT = MAX_BODY_MIB * 1024 * 1024;

test.each([
  [LIMIT, null],
  [LIMIT + 1, 'the file is over 64 MiB, the most the server accepts'],
])('a file of %i bytes has the problem %j', (size, problem) => {
  expect(sizeProblem(size)).toBe(problem);
});

const TAKEN: BcError = { kind: 'conflict', detail: "a different file named 'a.csv' is there" };
const LOST: BcError = { kind: 'internal', detail: 'network error: TypeError: Failed to fetch' };

test.each<[string, Parameters<typeof afterUpload>[0], string, string | null, boolean]>([
  ['a new file', { file_name: 'a.csv', already_present: false }, 'stored', null, true],
  ['the same file', { file_name: 'a.csv', already_present: true }, 'present', null, true],
  [
    'a refusal',
    new ApiError(TAKEN),
    'refused',
    "conflict: a different file named 'a.csv' is there",
    false,
  ],
  [
    'a lost connection',
    new ApiError(LOST, { mayHaveRun: true }),
    'unanswered',
    'No answer came (internal error: network error: TypeError: Failed to fetch), so it may have been stored. Choose it again: a second upload of the same file is safe.',
    false,
  ],
])('%s has its own status', (_, outcome, kind, detail, onServer) => {
  const status = afterUpload(outcome);
  expect(status.kind).toBe(kind);
  expect(statusDetail(status)).toBe(detail);
  expect(isOnServer({ name: 'a.csv', status })).toBe(onServer);
});

const files = (...statuses: FileStatus[]): FileUpload[] =>
  statuses.map((status, i) => ({ name: `${'abcd'[i]}.csv`, status }));
const REFUSED: FileStatus = { kind: 'refused', reason: 'conflict: taken' };

test.each<[FileUpload[], string]>([
  [files({ kind: 'sending' }, { kind: 'waiting' }), 'Uploading 1 of 2: a.csv…'],
  [files(REFUSED, { kind: 'waiting' }), 'Uploading 2 of 2: b.csv…'],
  [
    files(REFUSED, { kind: 'stored' }, { kind: 'present' }, { kind: 'stored' }),
    'Upload finished: 2 stored · 1 already there · 1 not stored',
  ],
])('an upload reads as one line (%#)', (uploads, line) => {
  expect(uploadLine(uploads)).toBe(line);
});

test.each<[FileUpload[], ReturnType<typeof closedPageToast>]>([
  [files({ kind: 'stored' }), { kind: 'success', message: 'Upload to card: 1 stored' }],
  [
    files({ kind: 'stored' }, REFUSED),
    { kind: 'error', message: 'Upload to card: 1 stored · 1 not stored\nb.csv: conflict: taken' },
  ],
])('a toast reports an upload whose page closed (%#)', (uploads, toast) => {
  expect(closedPageToast('card', uploads)).toEqual(toast);
});
