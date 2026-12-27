/** What the budget forms hold, and what a save sends for it. */
import type {
  BudgetIntent,
  BudgetPatch,
  BudgetRevisionView,
  IsoDate,
  ReviseBudgetArgs,
  RolloverPolicy,
  TagInfo,
} from '#lib/api/generated/contract.ts';
import { isIsoDate, type PeriodDefaults } from '#lib/period.ts';
import { type PeriodDraft, periodDraft, previewTarget, readPeriod } from '#lib/wasm.ts';

/** The fields of a revision as the form shows them. */
export interface RevisionDraft {
  /** A date box's text; empty while the date is incomplete. */
  effective: string;
  name: string;
  /** A number or an expression; blank for a budget that only tracks. */
  target: string;
  currency: string;
  intent: BudgetIntent;
  period: PeriodDraft;
  rollover: RolloverPolicy;
  tag: TagInfo | null;
}

/** What a draft without a revision to copy starts from. */
export interface DraftDefaults {
  currency: string;
  intent: BudgetIntent;
  period: PeriodDefaults;
}

/** A draft of `base` that takes effect on `effective`. */
export function draftOf(
  base: BudgetRevisionView | null,
  effective: IsoDate,
  defaults: DraftDefaults,
): RevisionDraft {
  return {
    effective,
    name: base?.name ?? '',
    // The expression keeps its text, where the amount alone would replace it.
    target: base?.target_expr ?? base?.target?.value ?? '',
    currency: base?.target?.currency_code ?? defaults.currency,
    intent: base?.intent ?? defaults.intent,
    period: periodDraft(base?.period ?? { type: 'monthly' }, defaults.period),
    rollover: base?.rollover ?? 'reset_to_zero',
    tag: base?.tag_filter ?? null,
  };
}

/** Everything a revision stores. */
export type RevisionContent = Omit<ReviseBudgetArgs, 'budget_id' | 'revision_id'>;

/** The revision `draft` describes, or why it describes none. */
export function readDraft(
  draft: RevisionDraft,
): { content: RevisionContent } | { problem: string } {
  if (!isIsoDate(draft.effective)) return { problem: 'Effective date must be YYYY-MM-DD' };
  const text = draft.target.trim();
  const target = previewTarget(text);
  if ('error' in target) return { problem: target.error };
  const read = readPeriod(draft.period);
  if ('error' in read) return { problem: read.error };
  if (draft.rollover === 'cap_at_target' && text === '') {
    return { problem: 'Cap at target requires a target amount' };
  }
  return {
    content: {
      effective_from: draft.effective,
      name: draft.name.trim() === '' ? null : draft.name,
      target: text === '' ? null : text,
      target_currency: text === '' ? null : draft.currency,
      intent: draft.intent,
      rollover: draft.rollover,
      period: read.period,
      tag_filter: draft.tag,
    },
  };
}

/**
 * The fields of `after` that differ from `before`, or `null` when they include
 * one that `amend_budget` cannot change.
 */
export function patchBetween(before: RevisionContent, after: RevisionContent): BudgetPatch | null {
  const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
  if (
    before.effective_from !== after.effective_from ||
    before.tag_filter?.id !== after.tag_filter?.id ||
    !same(before.period, after.period)
  ) {
    return null;
  }
  const patch: BudgetPatch = {};
  if (before.name !== after.name) patch.name = after.name;
  if (before.target !== after.target || before.target_currency !== after.target_currency) {
    patch.target =
      after.target === null || after.target_currency === null
        ? null
        : { text: after.target, currency_code: after.target_currency };
  }
  if (before.rollover !== after.rollover) patch.rollover = after.rollover;
  if (after.intent !== null && before.intent !== after.intent) patch.intent = after.intent;
  return patch;
}

/** The part of a revision that its form edits. */
function stored(revision: BudgetRevisionView): string {
  const { effective_from, name, target, target_expr, intent, period, rollover, tag_filter } =
    revision;
  return JSON.stringify([
    effective_from,
    name,
    target,
    target_expr,
    intent,
    period,
    rollover,
    tag_filter?.id,
  ]);
}

/** Whether `opened` was changed or removed since, going by the list `now`. */
export function isStale(opened: BudgetRevisionView, now: readonly BudgetRevisionView[]): boolean {
  const current = now.find(({ id }) => id === opened.id);
  return current === undefined || stored(current) !== stored(opened);
}

/**
 * The revision that a new one copies: the one in force on `on`, or the
 * earliest when they all start later.
 */
export function addSeed(
  revisions: readonly BudgetRevisionView[],
  on: IsoDate,
): BudgetRevisionView | null {
  const byDate = revisions.toSorted((a, b) => a.effective_from.localeCompare(b.effective_from));
  return byDate.findLast(({ effective_from }) => effective_from <= on) ?? byDate[0] ?? null;
}
