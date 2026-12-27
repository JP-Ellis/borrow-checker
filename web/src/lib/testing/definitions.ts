/** The commodities and metadata keys that a ledger defines, for tests and QA pages. */
import type { CommodityInfo, MetaKeyDefDto, MetaTypeDto } from '#lib/api/generated/contract.ts';

/** A currency with two decimals. `fields` changes what matters to the caller. */
export function commodity(
  code: string,
  symbol: string | null,
  fields: Partial<CommodityInfo> = {},
): CommodityInfo {
  return {
    id: code,
    code,
    symbol,
    aliases: [],
    decimals: 2,
    is_iso: symbol !== null,
    symbol_after: false,
    name: null,
    exchange: null,
    description: null,
    active_from: null,
    active_until: null,
    ...fields,
  };
}

export function metaKey(key: string, ty: MetaTypeDto): MetaKeyDefDto {
  return { key, ty, created_at: null };
}
