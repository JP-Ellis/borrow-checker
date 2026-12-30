import type { TokenInfo } from '#lib/api/generated/contract.ts';

/** A token that has a month to live on 30 December 2026, unless `over` says otherwise. */
export function token(
  kind: TokenInfo['kind'],
  name: string,
  over: Partial<TokenInfo> = {},
): TokenInfo {
  return {
    id: `id-${name}`,
    kind,
    name,
    created_at: '2026-11-01T12:00:00Z',
    last_used_at: null,
    expires_at: '2027-01-29T12:00:00Z',
    ...over,
  };
}
