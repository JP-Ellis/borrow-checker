/** The layout of a budget's progress bars, in percentages of their width. */
import type {
  Amount,
  BudgetTreeNode,
  DecimalString,
  Figure,
  NativePeriodRow,
} from '#lib/api/generated/contract.ts';
import { amountTone } from '#lib/display-meta.ts';
import { compareDecimals, fraction } from '#lib/wasm.ts';

/** The stacked parts of a tree row's bar. */
export interface Segments {
  /** Spend of the budget or its sub-budgets. */
  claimed: number;
  /** An envelope's spend that no sub-budget claims. */
  unallocated: number;
  /** Spend that no budget covers. */
  unbudgeted: number;
  /** Whether the parts would run past the bar's end. */
  overflows: boolean;
}

/** Where a tree row's bar reaches its target. The rest shows an overrun. */
export const TARGET_AT = 80;

const ONE = '1' as DecimalString;
const EMPTY: Segments = { claimed: 0, unallocated: 0, unbudgeted: 0, overflows: false };

/**
 * The parts of `node`'s bar against `target`. There are none without a target,
 * nor when the actual has no common currency with it.
 */
export function segments(
  node: Pick<BudgetTreeNode, 'actual' | 'claimed' | 'unallocated' | 'unbudgeted'>,
  target: Amount | null,
): Segments {
  if (target === null || amountTone(target.value) === 'neutral') return EMPTY;
  if (!comparable(node.actual, target)) return EMPTY;
  let room = 100;
  let total = 0;
  const take = (part: DecimalString) => {
    // `null` is a ratio too large to write.
    const ratio = fraction(part, target.value) ?? Infinity;
    // A net refund makes no progress towards a limit.
    const wanted = Math.max(Math.round(ratio * TARGET_AT), 0);
    const width = Math.min(wanted, room);
    total += wanted;
    room -= width;
    return width;
  };
  const claimed = take(node.claimed);
  const unallocated = take(node.unallocated);
  const unbudgeted = take(node.unbudgeted);
  return { claimed, unallocated, unbudgeted, overflows: total > 100 };
}

function comparable(actual: Figure | null, target: Amount): boolean {
  return actual?.every(({ currency_code }) => currency_code === target.currency_code) ?? true;
}

/**
 * Where a tree row's bar marks today, for the fraction of the window that has
 * passed. `null` before the window starts and once it is over.
 */
export function paceAt(elapsed: DecimalString | null): number | null {
  if (elapsed === null || compareDecimals(elapsed, ONE) >= 0) return null;
  return (fraction(elapsed, ONE) ?? 0) * TARGET_AT;
}

/** How full a native period's bar is. The whole bar is its target. */
export function fill({
  spent,
  effective_target: target,
}: Pick<NativePeriodRow, 'spent' | 'effective_target'>): number {
  if (spent === null || target === null) return 0;
  return Math.min(Math.max(fraction(spent.value, target.value) ?? 0, 0), 1) * 100;
}
