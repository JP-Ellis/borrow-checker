/** The state and text of an import run. */
import {
  ApiError,
  type BalanceCheckInfo,
  type CauseCount,
  type CommitResult,
  type DeclaredAccountInfo,
  type DiagnosticInfo,
  type FailureStageInfo,
  type ImportFailure,
  type ImportPreview,
  type ImportProfileInfo,
  type ImportProfiles,
  type ImportResult,
  type LegFateInfo,
  type PreviewLeg,
  type PreviewResult,
  type PreviewRow,
  type Reply,
  type RowFateInfo,
  type SourceOutcomeInfo,
  type UncheckedReasonInfo,
  type Warning,
} from '#lib/api/generated/contract.ts';

/** `StatusPill`'s tones. */
export type Tone = 'good' | 'warn' | 'bad' | 'muted';

/** What a command that ran came back with. A failure is a value, so that its caller must read it. */
export type Outcome<T> = T | ApiError;

/** The text for a reply from a newer server than this page. */
export const UNKNOWN_REPLY =
  'The server sent a reply this page does not understand. Reload the page.';

// MARK: Profiles

/** Why `profile` cannot preview, or `null` when it can. */
export function blockReason(profile: ImportProfileInfo, documentsRootSet: boolean): string | null {
  if (!documentsRootSet) return 'import.documents-root is not set';
  if (!profile.installed) return `importer \`${profile.importer}\` not installed`;
  return null;
}

/** The profile a `?profile=` value asks to preview, or `null` if it is absent or cannot run. */
export function autoStartTarget(wanted: string | null, listing: ImportProfiles): string | null {
  const profile = listing.profiles.find(({ name }) => name === wanted);
  if (profile === undefined || blockReason(profile, listing.documents_root_set) !== null) {
    return null;
  }
  return profile.name;
}

// MARK: Run state

/** Where the open profile's run stands. */
export type RunState =
  | { kind: 'idle' }
  /** Statement files are on their way to the server. */
  | { kind: 'uploading' }
  /** `preview_import` is in flight. */
  | { kind: 'previewing' }
  /** `changed`: a commit found the source changed and returned this preview. */
  | { kind: 'previewed'; preview: ImportPreview; changed: boolean }
  /** `commit_import` is in flight for this preview. */
  | { kind: 'committing'; preview: ImportPreview }
  /** `release_rejected_sources` is in flight from this preview. */
  | { kind: 'releasing'; preview: ImportPreview }
  /** The commit wrote a batch. */
  | { kind: 'done'; result: ImportResult; warnings: Warning[] }
  /** The run failed with a stage and message. */
  | { kind: 'failed'; failure: ImportFailure }
  /** The call itself failed. */
  | { kind: 'error'; message: string };

/** Whether a call is in flight, which disables every Upload, Preview, Commit and re-import button. */
export function isBusy(state: RunState): boolean {
  return state.kind === 'previewing' || isWriting(state);
}

/** Whether a call that writes is in flight. Nothing may replace the state until it answers. */
export function isWriting(state: RunState): boolean {
  return ['uploading', 'committing', 'releasing'].includes(state.kind);
}

/**
 * Whether the commit that led to `state` may have written. That covers a
 * failure that names its batch, and an error: a call that failed in transport
 * may still have committed on the server.
 */
export function mayHaveWritten(state: RunState): boolean {
  switch (state.kind) {
    case 'done':
    case 'error':
      return true;
    case 'failed':
      return state.failure.batch_id !== null;
    default:
      return false;
  }
}

/** The state a `preview_import` outcome leads to. */
export function afterPreview(outcome: Outcome<PreviewResult>): RunState {
  if (outcome instanceof ApiError) return { kind: 'error', message: outcome.message };
  switch (outcome.kind) {
    case 'ready':
      return { kind: 'previewed', preview: outcome, changed: false };
    case 'failed':
      return { kind: 'failed', failure: outcome };
    default:
      return { kind: 'error', message: UNKNOWN_REPLY };
  }
}

/** The state a `commit_import` outcome leads to. */
export function afterCommit(outcome: Outcome<Reply<CommitResult>>): RunState {
  if (outcome instanceof ApiError) return { kind: 'error', message: outcome.message };
  const { value, warnings } = outcome;
  switch (value.kind) {
    case 'imported':
      return { kind: 'done', result: value, warnings };
    case 'changed':
      return { kind: 'previewed', preview: value, changed: true };
    case 'failed':
      return { kind: 'failed', failure: value };
    default:
      return { kind: 'error', message: UNKNOWN_REPLY };
  }
}

const STAGES: Record<FailureStageInfo['kind'], string> = {
  unknown_importer: 'unknown-importer',
  importer: 'importer',
  engine: 'engine',
  source_changed: 'source-changed',
};

/** One sentence naming a failed run's stage and message. */
export function failureText({ stage, message }: ImportFailure): string {
  return `Import failed at the ${STAGES[stage.kind]} stage: ${message}`;
}

/** The toast for a release that failed. */
export function releaseErrorText(error: ApiError): string {
  return `Could not allow re-import: ${error.message}`;
}

// MARK: Counts

/** `<n> <noun>`, with the singular noun when `n` is one. */
export function countNoun(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** `<n> leg(s) skipped`. */
export function legsSkipped(n: number): string {
  return countNoun(n, 'leg skipped', 'legs skipped');
}

/** The counts that are not zero, each with its noun. */
function nonZero(counts: readonly [n: number, one: string, many: string][]): string[] {
  return counts.filter(([n]) => n > 0).map(([n, one, many]) => countNoun(n, one, many));
}

/** Whether a commit would create a transaction, attach a leg or apply an account declaration. */
export function wouldWrite(p: ImportPreview): boolean {
  return (
    p.new_transactions > 0 ||
    p.attached_postings > 0 ||
    p.declared.length > 0 ||
    p.would_create_accounts.length > 0
  );
}

/** The preview's counts on one line, led by "Nothing to import" when a commit would not write. */
export function summaryLine(p: ImportPreview): string {
  const counts = nonZero([
    [p.new_transactions, 'new', 'new'],
    [p.attached_postings, 'attach leg', 'attach legs'],
    [p.declared.length, 'account declaration', 'account declarations'],
    [p.already_imported, 'already imported', 'already imported'],
    [p.skipped_postings, 'leg skipped', 'legs skipped'],
    [p.skipped_rejected, 'rejected leg skipped', 'rejected legs skipped'],
  ]);
  return [...(wouldWrite(p) ? [] : ['Nothing to import']), ...counts].join(' · ');
}

/** The Commit button's label, which states its effect, or `null` when nothing would write. */
export function commitLabel(p: ImportPreview): string | null {
  const parts = nonZero([
    [p.new_transactions, 'new', 'new'],
    [p.attached_postings, 'attached', 'attached'],
  ]);
  if (parts.length > 0) return `Commit: ${parts.join(', ')}`;
  if (p.declared.length > 0) {
    const declarations = countNoun(
      p.declared.length,
      'account declaration',
      'account declarations',
    );
    return `Commit: apply ${declarations}`;
  }
  if (!wouldWrite(p)) return null;
  return `Commit: create ${countNoun(p.would_create_accounts.length, 'account', 'accounts')}`;
}

/** The warning above Commit: the legs it would skip and why, or `null` for none. */
export function skipWarning(p: ImportPreview): string | null {
  if (p.skipped_postings === 0) return null;
  const legs = countNoun(p.skipped_postings, 'leg', 'legs');
  if (p.skips_by_cause.length === 0) return `${legs} will be skipped.`;
  const causes = p.skips_by_cause.map(({ cause, postings }) => `${postings} ${cause}`);
  return `${legs} will be skipped: ${causes.join(', ')}.`;
}

/** What a run wrote, as counts. */
export interface WrittenCounts {
  created: number;
  attached: number;
  declared: number;
  skipped: number;
}

/** A run's counts on one line, zeros hidden. */
export function countsLine({ created, attached, declared, skipped }: WrittenCounts): string {
  const parts = nonZero([
    [created, 'new', 'new'],
    [attached, 'attached', 'attached'],
    [declared, 'account declaration', 'account declarations'],
    [skipped, 'skipped', 'skipped'],
  ]);
  return parts.length === 0 ? 'nothing written' : parts.join(' · ');
}

/** The line for the legs a commit kept out because the user deleted them, or `null` for none. */
export function rejectedLine(n: number): string | null {
  if (n === 0) return null;
  return `${countNoun(n, 'rejected leg skipped', 'rejected legs skipped')} (deleted earlier)`;
}

// MARK: Blockers and declarations

/** The hint under tags a run creates, as the CLI words it. */
export const TAG_HINT =
  'Tags named by the source are created automatically; rename or delete any that are typos.';

/** The command that creates account `path`, quoted for a POSIX shell. */
export function accountCreateCommand(path: string): string {
  const bare = /^[A-Za-z0-9:_./-]+$/.test(path);
  const argument = bare ? path : `'${path.replaceAll("'", String.raw`'\''`)}'`;
  return `borrow-checker account create ${argument}`;
}

/** The source files a run could not read or parse, in read order. */
export function failedSources(
  sources: readonly SourceOutcomeInfo[],
): { source: string; reason: string }[] {
  return sources.flatMap(({ source, status }) =>
    status.kind === 'failed' ? [{ source, reason: status.reason }] : [],
  );
}

/** The causes the blockers list item by item, by the labels `bc_core::SkipCause` gives them. */
const ITEMISED_CAUSES: readonly string[] = ['unresolved account', 'unregistered commodity'];

/** The skip causes that have no blocker list of their own. */
export function otherCauses(causes: readonly CauseCount[]): CauseCount[] {
  return causes.filter(({ cause }) => !ITEMISED_CAUSES.includes(cause));
}

/** One account open or close a source declares. */
export function declaredLine({ account, kind, date }: DeclaredAccountInfo): string {
  return `${kind.kind === 'open' ? 'Opens' : 'Closes'} ${account} on ${date}`;
}

const UNCHECKED: Record<UncheckedReasonInfo, string> = {
  missing_account: 'account does not exist',
  unknown_commodity: 'commodity is not registered',
  overflow: 'amounts too large to compare',
  ledger_unreadable: 'ledger could not be read',
};

/**
 * The line for one balance check, as the CLI words it. A difference shows as a
 * warning on its rows, so it has none.
 */
export function balanceCheckLine(check: BalanceCheckInfo): string | null {
  const { account, commodity, from, to, status } = check;
  const subject = `Balance check: ${account} ${commodity}`;
  switch (status.kind) {
    case 'agreed':
      return `${subject} agrees with source ${from}..${to}.`;
    case 'unchecked':
      return `${subject} not checked: ${UNCHECKED[status.reason]}.`;
    case 'differs':
      return null;
  }
}

/** A diagnostic that belongs to no row, with its location when it has one. */
export function diagnosticText(d: DiagnosticInfo): string {
  return d.location === '' ? rowDiagnosticText(d) : `${d.location}: ${rowDiagnosticText(d)}`;
}

/** A diagnostic under its row, which already shows the location. */
export function rowDiagnosticText({ cause, detail }: DiagnosticInfo): string {
  return `${cause}: ${detail}`;
}

// MARK: Fates

/** A row's fate without its payload: what one filter chip toggles. */
export type FateKind = RowFateInfo['kind'];

/** Each kind's label and pill tone, in chip order. */
export const FATES: Record<FateKind, { label: string; tone: Tone }> = {
  create: { label: 'create', tone: 'good' },
  attach: { label: 'attach', tone: 'good' },
  already_imported: { label: 'already imported', tone: 'muted' },
  conflict: { label: 'conflict', tone: 'bad' },
  skipped: { label: 'skipped', tone: 'warn' },
  rejected: { label: 'rejected', tone: 'muted' },
};

export const FATE_KINDS = Object.keys(FATES) as FateKind[];

/** The fates the rows table shows. */
export type FateFilter = ReadonlySet<FateKind>;

/** Every fate but the settled ones: already imported, and rejected. */
export const DEFAULT_FILTER: FateFilter = new Set(['create', 'attach', 'conflict', 'skipped']);

/** `filter` with `kind` shown if it was hidden, and hidden if it was shown. */
export function toggled(filter: FateFilter, kind: FateKind): FateFilter {
  return filter.symmetricDifference(new Set([kind]));
}

/**
 * Whether `kind`'s chip reveals `row`: a row of its fate, and for Skipped and
 * Rejected also a row of any fate with such a leg.
 */
function showsUnder(row: PreviewRow, kind: FateKind): boolean {
  if (row.fate.kind === kind) return true;
  return (
    (kind === 'skipped' || kind === 'rejected') && row.legs.some((leg) => leg.fate.kind === kind)
  );
}

/**
 * How many rows each chip reveals, in chip order. A row can count under several
 * chips, so the counts can sum to more than the rows.
 */
export function fateCounts(rows: readonly PreviewRow[]): [kind: FateKind, count: number][] {
  return FATE_KINDS.map((kind) => [kind, rows.filter((row) => showsUnder(row, kind)).length]);
}

/** Rows the table adds per "Show more". */
export const PAGE = 200;

/**
 * The first `limit` rows an enabled chip reveals, each with its index in `rows`,
 * and how many more there are.
 */
export function visibleRows(
  rows: readonly PreviewRow[],
  filter: FateFilter,
  limit: number,
): { shown: [index: number, row: PreviewRow][]; remaining: number } {
  const matching = [...rows.entries()].filter(([, row]) =>
    [...filter].some((kind) => showsUnder(row, kind)),
  );
  return {
    shown: matching.slice(0, limit),
    remaining: Math.max(0, matching.length - limit),
  };
}

/** A row's fate pill. */
export function fatePill(fate: RowFateInfo): { label: string; tone: Tone } {
  const { label, tone } = FATES[fate.kind];
  switch (fate.kind) {
    case 'skipped':
      return { label: `skipped: ${fate.cause}`, tone };
    case 'conflict':
      return { label: `conflict: ${countNoun(fate.owners.length, 'owner', 'owners')}`, tone };
    default:
      return { label, tone };
  }
}

/** The transaction an attach or already-imported row points at. */
export function fateOwner(fate: RowFateInfo): string | null {
  return fate.kind === 'attach' || fate.kind === 'already_imported' ? fate.owner : null;
}

/** Why a leg is not written, or `null` for one that is written or stored. */
export function legSkipNote(fate: LegFateInfo): string | null {
  switch (fate.kind) {
    case 'skipped':
      return `skipped: ${fate.cause}`;
    case 'rejected':
      return 'rejected';
    default:
      return null;
  }
}

/** The id that releases a rejected row: its deleted transaction. */
export function rowReleaseTarget(fate: RowFateInfo): string | null {
  return fate.kind === 'rejected' ? fate.deleted : null;
}

/**
 * The id that releases a leg the user deleted from a live transaction: its
 * tombstone. A leg of a rejected row has none, since its transaction releases
 * whole.
 */
export function legReleaseTarget(leg: Pick<PreviewLeg, 'fate' | 'tombstone'>): string | null {
  return leg.fate.kind === 'rejected' ? leg.tombstone : null;
}

/** What opening an owning transaction does. */
export type OwnerTarget =
  | { kind: 'register'; href: string }
  /** The transaction has no postings, so there is no register to open. */
  | { kind: 'not_found' }
  | { kind: 'failed'; message: string };

/** Where looking up an owner leads, given its first posting's account id. */
export function ownerTarget(account: Outcome<string | undefined>): OwnerTarget {
  if (account instanceof ApiError) return { kind: 'failed', message: account.message };
  if (account === undefined) return { kind: 'not_found' };
  return { kind: 'register', href: `/accounts/${account}` };
}
