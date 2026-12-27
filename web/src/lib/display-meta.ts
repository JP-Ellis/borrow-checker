import type { CommodityInfo, DecimalString } from '#lib/api/generated/contract.ts';
import { compareDecimals, type DisplayMeta } from '#lib/wasm.ts';

/**
 * How to write amounts in `code`. A code the served list lacks, or one asked
 * for before the list loads, takes two decimals and stands as its own symbol.
 */
export function displayMetaFor(code: string, currencies: readonly CommodityInfo[]): DisplayMeta {
  const known = currencies.find((c) => c.code.toUpperCase() === code.toUpperCase());
  if (known !== undefined) {
    return {
      code: known.code,
      symbol: known.symbol ?? known.code,
      decimals: known.decimals,
      is_iso: known.is_iso,
      symbol_after: known.symbol_after,
    };
  }
  return {
    code,
    symbol: code,
    decimals: 2,
    is_iso: /^[A-Z]{3}$/.test(code),
    symbol_after: false,
  };
}

export type AmountTone = 'positive' | 'negative' | 'neutral';

const ZERO = '0' as DecimalString;

/** The tone of the exact value, which can differ from the sign it rounds to. */
export function amountTone(value: DecimalString): AmountTone {
  const order = compareDecimals(value, ZERO);
  if (order === 0) return 'neutral';
  return order > 0 ? 'positive' : 'negative';
}
