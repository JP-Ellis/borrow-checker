/** What the transaction editor says about a balance, a save and its warnings. */
import type { ApiError, CommodityInfo, Warning } from '#lib/api/generated/contract.ts';
import type { BalanceState } from '#lib/wasm.ts';
import { amountsText } from './amounts.ts';

export const CONFLICT =
  'This transaction changed since you opened it. ' +
  'Your edits are still here. Copy what you need, then reload.';

/** Why a save failed. */
export function saveErrorText(cause: ApiError): string {
  const { error, message } = cause;
  switch (error.kind) {
    case 'conflict':
      return CONFLICT;
    case 'validation':
      return `Couldn't save: ${error.detail}`;
    case 'signed_out':
      return `Couldn't save: ${message}`;
    default:
      return `Couldn't save changes: ${message}`;
  }
}

/**
 * Why a new transaction was not created, or that it may have been: a retry
 * would then store it twice.
 */
export function createErrorText(cause: ApiError): string {
  if (cause.mayHaveRun) {
    return (
      `No answer came, so the transaction may have been saved: ${detailOf(cause)}. ` +
      'Your draft is still here. Look for it in the register before you save again.'
    );
  }
  return `Couldn't save: ${detailOf(cause)}. Your draft is still here.`;
}

/** What `createErrorText` says once the draft has closed. */
export function lostDraftText(cause: ApiError, date: string): string {
  return cause.mayHaveRun
    ? `No answer came for the new transaction on ${date}, so it may have been saved: ` +
        `${detailOf(cause)}. Look for it in the register before you enter it again.`
    : `The new transaction on ${date} was not saved: ${detailOf(cause)}.`;
}

/** The reason alone, with no full stop. */
function detailOf({ error, message }: ApiError): string {
  return (error.kind === 'validation' ? error.detail : message).replace(/\.+$/, '');
}

/** The save went through and reading the result back did not. */
export function refreshErrorText(cause: ApiError, statusSaved: boolean): string {
  const outcome = statusSaved
    ? "Saved, but couldn't"
    : "Saved, but the status change was not. Couldn't";
  return `${outcome} refresh the transaction: ${detailOf(cause)}. Use "Discard and reload" to keep editing.`;
}

/** A warning the server raised about a save, ready to show. */
export interface SaveWarning {
  /** The account whose leg it marks, if it concerns one. */
  account: string | null;
  text: string;
}

/** The toast for a save that warned: a headline, then a line for each warning. */
export function warningsText(warnings: readonly SaveWarning[]): string {
  return ['Transaction saved with warnings', ...warnings.map(({ text }) => text)].join('\n');
}

export function saveWarning(warning: Warning, currencies: readonly CommodityInfo[]): SaveWarning {
  const { kind, account_id: account, amounts, message } = warning;
  const unbalanced = kind === 'unbalanced' && amounts.length > 0;
  return {
    account,
    text: unbalanced ? `unbalanced by ${amountsText(amounts, currencies)}` : message,
  };
}

/** The line under the postings. */
export function balanceText(balance: BalanceState, currencies: readonly CommodityInfo[]): string {
  switch (balance.state) {
    case 'balanced':
      return 'balances';
    case 'inferred':
      return `balances — auto ${amountsText(balance.remainder, currencies)}`;
    case 'unbalanced':
      return `unbalanced — Σ = ${amountsText(balance.delta, currencies)}`;
    case 'ambiguous':
      return 'more than one blank amount';
    case 'invalid':
      return 'an amount does not parse';
    case 'empty':
      return 'no amounts yet';
  }
}
