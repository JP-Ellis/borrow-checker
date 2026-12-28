/** The state and text of a statement upload. */
import { ApiError, MAX_BODY_MIB, type StoredUpload } from '#lib/api/generated/contract.ts';
import type { ToastKind } from '#lib/stores/toasts.svelte.ts';
import type { Outcome, Tone } from './model.ts';

/** Where one chosen file stands. */
export type FileStatus =
  | { kind: 'waiting' }
  | { kind: 'sending' }
  | { kind: 'stored' }
  /** The same file was on the server before. */
  | { kind: 'present' }
  | { kind: 'refused'; reason: string }
  /** No answer came, so the server may have stored it. */
  | { kind: 'unanswered'; reason: string };

export interface FileUpload {
  name: string;
  status: FileStatus;
}

/** Each status's label and pill tone, in the order a summary counts them. */
export const FILE_STATUSES: Record<FileStatus['kind'], { label: string; tone: Tone }> = {
  waiting: { label: 'waiting', tone: 'muted' },
  sending: { label: 'sending', tone: 'muted' },
  stored: { label: 'stored', tone: 'good' },
  present: { label: 'already there', tone: 'good' },
  refused: { label: 'not stored', tone: 'bad' },
  unanswered: { label: 'unanswered', tone: 'warn' },
};

/**
 * Why a file of `size` bytes is not worth sending, or `null` when it is. The
 * server refuses it too, but closes the connection before the whole body has
 * arrived, and its answer can be lost with the connection.
 */
export function sizeProblem(size: number): string | null {
  return size > MAX_BODY_MIB * 2 ** 20
    ? `the file is over ${MAX_BODY_MIB} MiB, the most the server accepts`
    : null;
}

/** The status an upload's outcome leads to. */
export function afterUpload(outcome: Outcome<StoredUpload>): FileStatus {
  if (outcome instanceof ApiError) {
    return { kind: outcome.mayHaveRun ? 'unanswered' : 'refused', reason: outcome.message };
  }
  return { kind: outcome.already_present ? 'present' : 'stored' };
}

/** Whether the file is known to be on the server. */
export function isOnServer({ status }: FileUpload): boolean {
  return status.kind === 'stored' || status.kind === 'present';
}

/** What to say about a file beyond its label, or `null` for nothing. */
export function statusDetail(status: FileStatus): string | null {
  switch (status.kind) {
    case 'refused':
      return status.reason;
    case 'unanswered':
      return `No answer came (${status.reason}), so it may have been stored. Choose it again: a second upload of the same file is safe.`;
    default:
      return null;
  }
}

/** The file on its way, or what became of them all once none is left to send. */
export function uploadLine(files: readonly FileUpload[]): string {
  const current = files.findIndex(
    ({ status }) => status.kind === 'waiting' || status.kind === 'sending',
  );
  const file = files[current];
  if (file !== undefined) return `Uploading ${current + 1} of ${files.length}: ${file.name}…`;
  return `Upload finished: ${countsByStatus(files)}`;
}

/** The toast for an upload that finished after its page closed. */
export function closedPageToast(
  profile: string,
  files: readonly FileUpload[],
): { kind: ToastKind; message: string } {
  const problems = files.flatMap(({ name, status }) => {
    const detail = statusDetail(status);
    return detail === null ? [] : [`${name}: ${detail}`];
  });
  return {
    kind: problems.length === 0 ? 'success' : 'error',
    message: [`Upload to ${profile}: ${countsByStatus(files)}`, ...problems].join('\n'),
  };
}

/** The toast for files chosen while the page could not send them. */
export const UPLOAD_NOT_STARTED =
  'Nothing was uploaded, because an import or another upload was running. Choose the files again.';

function countsByStatus(files: readonly FileUpload[]): string {
  return Object.entries(FILE_STATUSES)
    .map(
      ([kind, { label }]) => [files.filter((f) => f.status.kind === kind).length, label] as const,
    )
    .filter(([n]) => n > 0)
    .map(([n, label]) => `${n} ${label}`)
    .join(' · ');
}
