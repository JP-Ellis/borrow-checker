/** What the Access section says about tokens, and the dates it sends. */
import type { IsoDate, IsoTimestamp, TokenInfo } from '#lib/api/generated/contract.ts';
import { isoDate } from '#lib/period.ts';

export function isExpired(token: TokenInfo, now: Date): boolean {
  return new Date(token.expires_at) <= now;
}

/** When `token` stops working. */
export function expiryText(token: TokenInfo, now: Date): string {
  if (isExpired(token, now)) return 'expired';
  // Each use moves a login token's expiry on.
  if (token.kind === 'login') return 'ends after 30 days unused';
  return `expires ${day(new Date(token.expires_at))}`;
}

/** When `token` was last used, by calendar day in the local time zone. */
export function lastUsedText(token: TokenInfo, now: Date): string {
  if (token.last_used_at === null) return 'never used';
  const used = new Date(token.last_used_at);
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (isoDate(used) === isoDate(now)) return 'last used today';
  if (isoDate(used) === isoDate(yesterday)) return 'last used yesterday';
  return `last used ${day(used)}`;
}

/** Such as `5 Sep 2027`, in the local time zone. */
function day(date: Date): string {
  const parts = new Intl.DateTimeFormat('en-US', {
    calendar: 'iso8601',
    numberingSystem: 'latn',
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  }).formatToParts(date);
  const part = (type: Intl.DateTimeFormatPartTypes) => parts.find((p) => p.type === type)?.value;
  return `${part('day')} ${part('month')} ${part('year')}`;
}

/** What signing out everywhere does to the machine tokens among `tokens`. */
export function machineTokenWarning(tokens: TokenInfo[] | undefined, now: Date): string {
  if (tokens === undefined) return 'Any machine token will stop working.';
  const live = tokens.filter((token) => token.kind === 'machine' && !isExpired(token, now)).length;
  if (live === 0) return 'No machine token is in use.';
  return `${live} machine ${live === 1 ? 'token' : 'tokens'} will stop working.`;
}

/** The day a new token expires unless the person picks another. */
export function defaultExpiry(now: Date): IsoDate {
  const next = new Date(now);
  next.setFullYear(now.getFullYear() + 1);
  return isoDate(next);
}

/** The last second of `date` in the local time zone. */
export function endOfDay(date: IsoDate): IsoTimestamp {
  return new Date(`${date}T23:59:59`).toISOString();
}
