/** The text of the History section. */
import type { BatchState, ImportBatchInfo } from '#lib/api/generated/contract.ts';
import { countNoun, countsLine, type Tone } from './model.ts';

/** The outcome cell of a run that never finished. */
export const INCOMPLETE_TEXT =
  'Run stopped before finishing; rows already written stay until discarded';

const STATE_TONES: Record<BatchState['kind'], Tone> = {
  complete: 'good',
  incomplete: 'warn',
  discarded: 'muted',
};

/** A batch's state pill. */
export function statePill({ kind }: BatchState): { label: string; tone: Tone } {
  return { label: kind, tone: STATE_TONES[kind] };
}

export function isDiscarded(batch: Pick<ImportBatchInfo, 'state'>): boolean {
  return batch.state.kind === 'discarded';
}

/** The batch's profile, or its importer once the profile is gone. */
export function batchName({ profile, importer }: ImportBatchInfo): string {
  return profile ?? importer;
}

/** The outcome cell: the run's counts, or why there are none. */
export function outcomeText({ state, counts }: ImportBatchInfo): string {
  if (state.kind === 'incomplete') return INCOMPLETE_TEXT;
  if (counts === null) return 'no counts recorded';
  return countsLine({
    created: counts.new_transactions,
    attached: counts.attached_postings,
    // A batch records no count of its declarations.
    declared: 0,
    skipped: counts.skipped_postings,
  });
}

/**
 * An RFC 3339 timestamp as `YYYY-MM-DD HH:MM` in `timeZone`, by default the
 * browser's. Text that is no timestamp stays as it is.
 */
export function shortTimestamp(raw: string, timeZone?: string): string {
  const instant = Date.parse(raw);
  // biome-ignore lint/style/noRestrictedGlobals: an instant, not an amount.
  if (Number.isNaN(instant)) return raw;
  const parts = new Intl.DateTimeFormat('en-US', {
    timeZone,
    calendar: 'iso8601',
    numberingSystem: 'latn',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    hourCycle: 'h23',
  }).formatToParts(instant);
  const part = (type: Intl.DateTimeFormatPartTypes) => parts.find((p) => p.type === type)?.value;
  return `${part('year')}-${part('month')}-${part('day')} ${part('hour')}:${part('minute')}`;
}

/** The expanded row's lines: start, finish and full counts. */
export function detailLines(batch: ImportBatchInfo, timeZone?: string): string[] {
  const { started_at, finished_at, counts } = batch;
  const run = [
    `Started ${shortTimestamp(started_at, timeZone)}`,
    finished_at === null ? 'Never finished' : `Finished ${shortTimestamp(finished_at, timeZone)}`,
  ];
  if (counts === null) return [...run, 'No counts recorded'];
  return [
    ...run,
    countNoun(counts.new_transactions, 'new transaction', 'new transactions'),
    countNoun(counts.attached_postings, 'attached posting', 'attached postings'),
    countNoun(counts.skipped_postings, 'skipped posting', 'skipped postings'),
  ];
}

/** Whether a `?discard=` value asks to arm the highlighted batch's discard. */
export function armRequested(value: string | null): boolean {
  return value === '1';
}

/**
 * Whether the highlighted batch should scroll into view. A row scrolls once, so
 * a later commit or discard leaves the page where the user put it.
 */
export function shouldScroll(lastScrolled: string | null, batch: string): boolean {
  return lastScrolled !== batch;
}
