/** Invented budget replies for tests and QA pages: each builder patches a plain one. */
import type {
  BudgetOverview,
  BudgetRevisionView,
  BudgetRowTransaction,
  BudgetSummary,
  BudgetTreeNode,
  DecimalString,
  NativePeriodRow,
  Transaction,
} from '#lib/api/generated/contract.ts';
import { amount } from './accounts.ts';
import { registerRow } from './register.ts';

const ZERO = amount('0').value;

export function decimal(text: string): DecimalString {
  return amount(text).value;
}

/** A quiet monthly limit on an account of its own. */
export function budgetNode(label: string, patch: Partial<BudgetTreeNode> = {}): BudgetTreeNode {
  const id = label.toLowerCase().replaceAll(' ', '-');
  return {
    id,
    kind: 'budget',
    account_id: id,
    label,
    tag_filter: null,
    actual: null,
    target: null,
    target_expr: null,
    intent: 'limit',
    default_intent: 'limit',
    claimed: ZERO,
    unallocated: ZERO,
    unbudgeted: ZERO,
    verdict: null,
    ratio: null,
    worst_descendant: null,
    mixed: false,
    double_counted: false,
    over_allocated: false,
    sign_flip: false,
    native_period_label: 'monthly',
    has_mixed_period: false,
    rollover: 'reset_to_zero',
    children: [],
    unvalued: [],
    ...patch,
  };
}

/** A budget that spent `spent` of `target`, both in AUD. */
export function spentNode(
  label: string,
  spent: string,
  target: string,
  patch: Partial<BudgetTreeNode> = {},
): BudgetTreeNode {
  return budgetNode(label, {
    actual: [amount(spent)],
    target: amount(target),
    claimed: decimal(spent),
    ...patch,
  });
}

/** An account's row over `children`. */
export function accountNode(
  label: string,
  children: BudgetTreeNode[],
  patch: Partial<BudgetTreeNode> = {},
): BudgetTreeNode {
  return budgetNode(label, { kind: 'account', intent: null, rollover: null, children, ...patch });
}

/** The leftover row under the budget or account `parent`. */
export function leftoverNode(
  kind: 'unallocated' | 'unbudgeted',
  parent: string,
  patch: Partial<BudgetTreeNode> = {},
): BudgetTreeNode {
  return budgetNode(`↳ ${kind}`, {
    id: `${kind}:${parent}`,
    kind,
    account_id: parent,
    intent: kind === 'unallocated' ? 'limit' : null,
    rollover: null,
    ...patch,
  });
}

export function budgetSummary(patch: Partial<BudgetSummary> = {}): BudgetSummary {
  return { red: 0, warn: 0, green: 0, unbudgeted: [], has_unvalued: false, ...patch };
}

/** The reply for a window that is over. */
export function budgetOverviewOf(
  nodes: BudgetTreeNode[],
  patch: Partial<BudgetOverview> = {},
): BudgetOverview {
  return { summary: budgetSummary(), nodes, elapsed_fraction: decimal('1'), ...patch };
}

/** An untargeted period named after its first day. Nothing reads its last. */
export function nativePeriod(start: string, patch: Partial<NativePeriodRow> = {}): NativePeriodRow {
  return {
    label: start,
    period_start: start,
    period_end: start,
    effective_target: null,
    spent: null,
    unvalued: [],
    verdict: null,
    ratio: null,
    ...patch,
  };
}

/** `value` as a finished load. */
export function loaded<T>(value: T) {
  return { value, error: undefined, busy: false };
}

/** An open-ended monthly limit of A$600 from 1 January 2026, for the window shown. */
export function budgetRevision(patch: Partial<BudgetRevisionView> = {}): BudgetRevisionView {
  return {
    id: 'rev-1',
    effective_from: '2026-01-01',
    reign_end: null,
    name: null,
    target: amount('600.00'),
    target_expr: null,
    intent: 'limit',
    sign_flip: false,
    period: { type: 'monthly' },
    period_label: 'monthly',
    rollover: 'reset_to_zero',
    tag_filter: null,
    window_overlap: { start: '2026-06-01', end: '2026-07-01', covers_full_window: true },
    ...patch,
  };
}

/** A transaction that a budget row counts by its postings `counted`. */
export function countedRow(
  transaction: Partial<Transaction> & { id: string },
  counted: string[],
  patch: Partial<BudgetRowTransaction> = {},
): BudgetRowTransaction {
  return {
    transaction: registerRow(transaction).transaction,
    bucket: null,
    double_counted: false,
    counted,
    contribution: null,
    unvalued: [],
    ...patch,
  };
}
