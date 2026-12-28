/** Links into Settings → Accounts, and what one asks for. */
import { ACCOUNT_TYPES } from '#lib/accounts/tree.ts';
import type { AccountType } from '#lib/api/generated/contract.ts';

export const ACCOUNTS_HREF = '/settings?section=accounts';

/** The accounts table with a new row of `type`, under the account `parent`. */
export function newAccountHref(type: AccountType, parent: string): string {
  return `${ACCOUNTS_HREF}&new=${type.toLowerCase()}&parent=${encodeURIComponent(parent)}`;
}

/** The accounts table with the row of the account `id` focused. */
export function focusAccountHref(id: string): string {
  return `${ACCOUNTS_HREF}&focus=${encodeURIComponent(id)}`;
}

/** What a link asks of the accounts table once it has loaded. */
export interface AccountEntry {
  /** A new row to open, with its starting type and parent. */
  draft: { type: AccountType | null; parent: string | null } | null;
  /** The account whose row to focus. */
  focus: string | null;
}

/**
 * Reads a link's request, or `null` when it makes none. Any `new=` opens a row,
 * typed if it names a type. `parent=` counts only beside it, and an empty
 * `parent=` or `focus=` counts as absent.
 */
export function entryFromQuery(query: Pick<URLSearchParams, 'get'>): AccountEntry | null {
  const type = query.get('new');
  const focus = query.get('focus') || null;
  if (type === null && focus === null) return null;
  return {
    draft:
      type === null
        ? null
        : {
            type: ACCOUNT_TYPES.find((known) => known.toLowerCase() === type) ?? null,
            parent: query.get('parent') || null,
          },
    focus,
  };
}
