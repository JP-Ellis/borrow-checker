/** The state and text of discarding a batch. */
import {
  ApiError,
  type DiscardCounts,
  type DiscardDependant,
  type DiscardPreview,
} from '#lib/api/generated/contract.ts';
import { shortTimestamp } from './history.ts';
import { countNoun, type Outcome, UNKNOWN_REPLY } from './model.ts';

/** Whether the consequences describe a discard to come or one done. */
export type Tense = 'future' | 'past';

/** One consequence sentence. `warn` marks the user's own work being lost. */
export interface Consequence {
  warn: boolean;
  text: string;
}

interface Line {
  count: keyof DiscardCounts;
  one: string;
  many: string;
  qualifier?: string;
  predicate: string;
  warn?: true;
}

const BY_IMPORT = 'made by this import';
const CREATED = 'created by this import';
const OTHER_BATCHES = 'from other batches';

/** The countable consequences in risk order. */
const LINES: readonly Line[] = [
  {
    count: 'edited_postings',
    one: 'posting',
    many: 'postings',
    qualifier: 'you edited',
    predicate: 'lost',
    warn: true,
  },
  {
    count: 'reconciled_postings',
    one: 'posting',
    many: 'postings',
    qualifier: 'in reconciled transactions',
    predicate: 'lost',
    warn: true,
  },
  {
    count: 'flagged_postings',
    one: 'posting',
    many: 'postings',
    qualifier: 'in flagged transactions',
    predicate: 'lost',
    warn: true,
  },
  {
    count: 'reverted_edits',
    one: 'edit',
    many: 'edits',
    qualifier: BY_IMPORT,
    predicate: 'reverted',
  },
  {
    count: 'kept_edits',
    one: 'edit',
    many: 'edits',
    qualifier: BY_IMPORT,
    predicate: 'kept, since changed',
  },
  {
    count: 'kept_added_postings',
    one: 'posting',
    many: 'postings',
    qualifier: 'added by this import to an edit since changed',
    predicate: 'kept',
  },
  {
    count: 'restored_transactions',
    one: 'transaction',
    many: 'transactions',
    qualifier: 'deleted by this import',
    predicate: 'restored',
  },
  {
    count: 'other_batch_references_removed',
    one: 'reference',
    many: 'references',
    qualifier: OTHER_BATCHES,
    predicate: 'removed with their transactions',
  },
  {
    count: 'other_batch_references_tombstoned',
    one: 'reference',
    many: 'references',
    qualifier: OTHER_BATCHES,
    predicate: 'left as tombstones',
  },
  {
    count: 'detached_adopted',
    one: 'adopted posting',
    many: 'adopted postings',
    predicate: 'kept but detached from this import',
  },
  {
    count: 'freed_tombstones',
    one: 'tombstone slot',
    many: 'tombstone slots',
    predicate: 'freed',
  },
  { count: 'removed_tags', one: 'tag', many: 'tags', qualifier: CREATED, predicate: 'removed' },
  {
    count: 'kept_tags',
    one: 'tag',
    many: 'tags',
    qualifier: CREATED,
    predicate: 'kept, since applied elsewhere',
  },
  {
    count: 'removed_accounts',
    one: 'account',
    many: 'accounts',
    qualifier: CREATED,
    predicate: 'removed',
  },
  {
    count: 'kept_accounts',
    one: 'account',
    many: 'accounts',
    qualifier: CREATED,
    predicate: 'kept, since named elsewhere',
  },
  {
    count: 'reverted_fields',
    one: 'account field',
    many: 'account fields',
    qualifier: 'filled by this import',
    predicate: 'cleared',
  },
];

/**
 * A discard's consequences in risk order, zero counts hidden, then the removal
 * line. A discard that only takes back edits and deletes has no removal line.
 */
export function consequences(counts: DiscardCounts, tense: Tense): Consequence[] {
  const lines = LINES.filter(({ count }) => counts[count] > 0).map((line): Consequence => {
    const n = counts[line.count];
    const subject = [countNoun(n, line.one, line.many), line.qualifier ?? []].flat().join(' ');
    const verb = tense === 'future' ? 'will be' : n === 1 ? 'was' : 'were';
    return { warn: line.warn ?? false, text: `${subject} ${verb} ${line.predicate}.` };
  });
  if (removes(counts)) lines.push({ warn: false, text: removalLine(counts, tense) });
  return lines;
}

/**
 * Whether to state the postings removed. Only a discard that removes none and
 * takes back an edit or a delete leaves them out.
 */
function removes(counts: DiscardCounts): boolean {
  return (
    counts.removed_postings > 0 ||
    (counts.reverted_edits === 0 && counts.restored_transactions === 0)
  );
}

/**
 * The postings a discard removes, then the transactions it leaves empty.
 *
 * `removed_transactions` counts only the transactions left empty and swept, so
 * it never reads as the postings' container.
 */
function removalLine(counts: DiscardCounts, tense: Tense): string {
  const future = tense === 'future';
  const lead = future ? 'Removes' : 'Removed';
  const postings = countNoun(counts.removed_postings, 'posting', 'postings');
  const swept = counts.removed_transactions;
  if (swept === 0) return `${lead} ${postings}.`;
  const [one, many] = future ? ['is', 'are'] : ['was', 'were'];
  const transactions = countNoun(swept, 'transaction', 'transactions');
  return `${lead} ${postings}; ${transactions} ${swept === 1 ? one : many} left empty and removed.`;
}

/** The confirm button's label, which states what the discard takes back. */
export function confirmLabel(counts: DiscardCounts): string {
  const parts: string[] = [];
  if (removes(counts)) {
    parts.push(`remove ${countNoun(counts.removed_postings, 'posting', 'postings')}`);
  }
  if (counts.reverted_edits > 0) {
    parts.push(`revert ${countNoun(counts.reverted_edits, 'edit', 'edits')}`);
  }
  if (counts.restored_transactions > 0) {
    const restored = countNoun(counts.restored_transactions, 'transaction', 'transactions');
    parts.push(`restore ${restored}`);
  }
  return `Discard: ${parts.join(', ')}`;
}

/** How the discard can be undone. `snapshotPlanned` is `backup.auto-pre-discard`. */
export function safetyLine(snapshotPlanned: boolean): Consequence {
  return snapshotPlanned
    ? {
        warn: false,
        text: 'A snapshot is taken first. Discard has no undo; restoring the snapshot is the way back.',
      }
    : {
        warn: true,
        text: 'No snapshot will be taken (`backup.auto-pre-discard` is off). This cannot be reversed.',
      };
}

/** An armed discard panel's state. */
export type DiscardState =
  | { kind: 'loading' }
  /** The discard can run. `counts` come from a run that was rolled back. */
  | { kind: 'ready'; counts: DiscardCounts; snapshot_planned: boolean }
  /** These later batches must be discarded first. */
  | { kind: 'blocked'; dependants: DiscardDependant[] }
  | { kind: 'error'; message: string };

/** The previewed counts, or `null` unless the discard can run. */
export function readyCounts(state: DiscardState): DiscardCounts | null {
  return state.kind === 'ready' ? state.counts : null;
}

/** The state a `preview_discard` outcome leads to. */
export function afterPreviewDiscard(outcome: Outcome<DiscardPreview>): DiscardState {
  if (outcome instanceof ApiError) return { kind: 'error', message: outcome.message };
  switch (outcome.kind) {
    case 'ready':
    case 'blocked':
      return outcome;
    default:
      return { kind: 'error', message: UNKNOWN_REPLY };
  }
}

/** What a failed `discard_batch` means. */
export type DiscardFailure =
  /** A later batch landed since the preview. */
  { kind: 'blocked' } | { kind: 'already_discarded' } | { kind: 'other'; message: string };

/**
 * Classifies a failed `discard_batch`. `nowDiscarded` is whether History shows
 * the batch discarded, which wins over the kind of error.
 */
export function classify(error: ApiError, nowDiscarded: boolean): DiscardFailure {
  if (nowDiscarded) return { kind: 'already_discarded' };
  if (error.error.kind === 'conflict') return { kind: 'blocked' };
  return { kind: 'other', message: error.message };
}

/**
 * Whether `batch` is the one whose `discard_batch` call is in flight, which
 * disables its Confirm and Cancel.
 */
export function isDiscarding(discarding: string | null, batch: string): boolean {
  return discarding === batch;
}

/** Whether a discard did what its preview said. */
export function sameCounts(a: DiscardCounts, b: DiscardCounts): boolean {
  return Object.entries(a).every(([count, n]) => b[count as keyof DiscardCounts] === n);
}

/** A blocking batch and what it built on the one to discard. */
export function dependantText(d: DiscardDependant, timeZone?: string): string {
  const built: string[] = [];
  if (d.postings > 0) {
    const postings = countNoun(d.postings, 'posting', 'postings');
    built.push(`${postings} on ${countNoun(d.transactions, 'transaction', 'transactions')}`);
  }
  if (d.edited > 0 || built.length === 0) {
    built.push(`${countNoun(d.edited, 'transaction', 'transactions')} edited or deleted`);
  }
  const started = shortTimestamp(d.started_at, timeZone);
  return `${d.importer} batch from ${started}: ${built.join('; ')}`;
}
