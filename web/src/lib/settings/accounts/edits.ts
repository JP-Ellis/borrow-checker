/** The staged edits of one saved account, held against what the server last sent. */
import type { AccountDetail } from '#lib/api/generated/contract.ts';
import { type AccountFields, changeOf, editedSince, type Money } from './fields.ts';

export interface RowError {
  message: string;
  /** Whether the account changed after the edits began, so only a reload helps. */
  conflict: boolean;
}

export interface AccountEdit {
  /** The account the edits began from. Save hands its event count back. */
  base: AccountDetail;
  /** Only what the user changed. */
  fields: Partial<AccountFields>;
  /** What a save sent, when no answer to it came. */
  unanswered?: Partial<AccountFields> | undefined;
  /** Why the last save failed. */
  error?: RowError | undefined;
}

export function isDirty(
  account: AccountDetail,
  fields: Partial<AccountFields>,
  money: Money,
): boolean {
  return changeOf(account, fields, money).state !== 'none';
}

/**
 * `edit` once the server lists the account as `stored`.
 *
 * An edit of an account that another writer changed keeps its old base, so its
 * save is refused instead of undoing the other change. It ends when `stored`
 * already holds what it asks for. A save with no answer turns out to have run
 * when `stored` holds what it sent, and leaves only what was typed after it.
 */
export function rebased(
  stored: AccountDetail,
  edit: AccountEdit | undefined,
  money: Money,
): AccountEdit {
  if (edit === undefined) return { base: stored, fields: {} };
  const { base, fields, unanswered } = edit;
  if (stored.event_count === base.event_count) return { ...edit, base: stored };
  if (unanswered !== undefined && !isDirty(stored, unanswered, money)) {
    return { base: stored, fields: editedSince(unanswered, fields) };
  }
  if (isDirty(base, fields, money) && isDirty(stored, fields, money)) return edit;
  return { base: stored, fields: {} };
}
