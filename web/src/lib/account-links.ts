/** Links into Settings → Accounts. */
import type { AccountType } from '#lib/api/generated/contract.ts';

const ACCOUNTS = '/settings?section=accounts';

/** The accounts table with a new row of `type`, under the account `parent`. */
export function newAccountHref(type: AccountType, parent: string): string {
  return `${ACCOUNTS}&new=${type.toLowerCase()}&parent=${encodeURIComponent(parent)}`;
}

/** The accounts table with the row of the account `id` focused. */
export function focusAccountHref(id: string): string {
  return `${ACCOUNTS}&focus=${encodeURIComponent(id)}`;
}
