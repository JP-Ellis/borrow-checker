/** The words and colours of the budget page. */
import type {
  Amount,
  BudgetIntent,
  BudgetRevisionView,
  BudgetSummary,
  BudgetTreeNode,
  CommodityInfo,
  RolloverPolicy,
  RowKind,
  Verdict,
} from '#lib/api/generated/contract.ts';
import { displayMetaFor } from '#lib/display-meta.ts';
import { formatAmount } from '#lib/wasm.ts';

// MARK: Amounts

/** `amount` with its symbol. Only a negative carries a sign. */
export function moneyText(amount: Amount, currencies: readonly CommodityInfo[]): string {
  return formatAmount(amount, displayMetaFor(amount.currency_code, currencies), 'magnitude');
}

/** The figure alone, for a line that already shows the currency. */
export function valueText(amount: Amount, currencies: readonly CommodityInfo[]): string {
  const meta = displayMetaFor(amount.currency_code, currencies);
  return formatAmount(amount, { ...meta, symbol: '', is_iso: false }, 'magnitude').trim();
}

/**
 * Names the spend that a row's total leaves out, or `null` when it has it all.
 * Each value keeps its currency code, since the label is about which currency
 * is missing.
 */
export function unvaluedLabel(unvalued: readonly Amount[]): string | null {
  if (unvalued.length === 0) return null;
  const parts = unvalued.map(({ value, currency_code }) => `${value} ${currency_code}`);
  return `excludes ${parts.join(', ')}`;
}

/** The unbudgeted totals of each root, in the order the server lists them. */
export function unbudgetedByRoot(
  entries: BudgetSummary['unbudgeted'],
): { root: string; amounts: Amount[] }[] {
  const groups: { root: string; amounts: Amount[] }[] = [];
  for (const [root, amount] of entries) {
    const last = groups.at(-1);
    if (last?.root === root) last.amounts.push(amount);
    else groups.push({ root, amounts: [amount] });
  }
  return groups;
}

// MARK: Verdicts

const COLOURS: Record<Verdict, string> = {
  good: 'var(--bc-good)',
  warn: 'var(--bc-warn)',
  bad: 'var(--bc-bad)',
};

export function verdictColour(verdict: Verdict | null): string {
  return verdict === null ? 'var(--bc-ink-mute)' : COLOURS[verdict];
}

type Counts = Pick<BudgetSummary, 'red' | 'warn' | 'green'>;

/** How many rows got each verdict, worst first, without the verdicts no row got. */
export function verdictCounts({ red, warn, green }: Counts): { verdict: Verdict; text: string }[] {
  const all: [Verdict, number, string][] = [
    ['bad', red, 'red'],
    ['warn', warn, 'warn'],
    ['good', green, 'ok'],
  ];
  return all
    .filter(([, count]) => count > 0)
    .map(([verdict, count, word]) => ({ verdict, text: `${count} ${word}` }));
}

/** `verdictCounts` as one line. */
export function verdictLine(counts: Counts): string {
  return (
    verdictCounts(counts)
      .map(({ text }) => text)
      .join(' · ') || 'no verdicts'
  );
}

// MARK: Rows

/** The mark in front of a target: at most, at least or about. */
export const INTENT_GLYPHS: Record<BudgetIntent, string> = { limit: '≤', goal: '≥', estimate: '≈' };

export const INTENT_LABELS: Record<BudgetIntent, string> = {
  limit: 'Limit',
  goal: 'Goal',
  estimate: 'Estimate',
};

export const ROLLOVER_LABELS: Record<RolloverPolicy, string> = {
  reset_to_zero: 'Reset to zero',
  carry_forward: 'Carry forward',
  cap_at_target: 'Cap at target',
};

/** What removing `revisions[index]` does to the dates it covers. `revisions` runs oldest first. */
export function removalEffect(
  revisions: readonly Pick<BudgetRevisionView, 'effective_from' | 'reign_end'>[],
  index: number,
): string {
  const until = revisions[index]?.reign_end ?? null;
  const before = revisions[index - 1];
  if (before === undefined) {
    return `The budget then starts on ${until} and counts nothing before that.`;
  }
  const end = until === null ? 'with no end date' : `until ${until}`;
  return `The revision from ${before.effective_from} then continues ${end}.`;
}

/** The parts of the row above that a row's own label depends on. */
export type ParentRow = Pick<BudgetTreeNode, 'account_id' | 'label' | 'target'>;

/** What a row of leftover spend stands for, or `null` for any other row. */
export function leftoverTitle(kind: RowKind, parent: string): string | null {
  switch (kind) {
    case 'unallocated':
      return `${parent}'s budget not claimed by a sub-budget`;
    case 'unbudgeted':
      return `Spend under ${parent} with no budget`;
    case 'budget':
    case 'account':
      return null;
  }
}

/**
 * The `#tag` a row shows for its label when that label is only a tag, else
 * `null`.
 *
 * The server labels a filtered budget on its parent row's account by its tag's
 * path below the parent's tag. A revision's name replaces that label, so the
 * label must also be whole segments at the end of the tag's path.
 */
export function tagChip(
  { label, tag_filter, account_id }: Pick<BudgetTreeNode, 'label' | 'tag_filter' | 'account_id'>,
  parent: Pick<ParentRow, 'account_id'> | null,
): string | null {
  if (tag_filter === null || parent?.account_id !== account_id) return null;
  return `:${tag_filter.path}`.endsWith(`:${label}`) ? `#${label}` : null;
}
