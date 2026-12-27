import type { AccountDetail } from '#lib/api/generated/contract.ts';

/**
 * The account's default commodity, then its open and close dates, such as
 * `AUD · opened 2026-01-05`. It leaves out what the account lacks.
 */
export function metaText({
  commodity_codes,
  opened_on,
  closed_on,
}: Pick<AccountDetail, 'commodity_codes' | 'opened_on' | 'closed_on'>): string {
  const parts = commodity_codes.slice(0, 1);
  if (opened_on !== null) parts.push(`opened ${opened_on}`);
  if (closed_on !== null) parts.push(`closed ${closed_on}`);
  return parts.join(' · ');
}
