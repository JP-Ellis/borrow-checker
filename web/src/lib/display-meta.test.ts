import { expect, test } from 'vitest';
import type { CommodityInfo, DecimalString } from '#lib/api/generated/contract.ts';
import { amountTone, displayMetaFor } from '#lib/display-meta.ts';
import type { DisplayMeta } from '#lib/wasm.ts';

const AUD: CommodityInfo = {
  id: 'commodity_1',
  code: 'AUD',
  symbol: 'A$',
  aliases: [],
  decimals: 2,
  is_iso: true,
  symbol_after: false,
};
const GOLD: CommodityInfo = {
  ...AUD,
  id: 'commodity_2',
  code: 'GOLD',
  symbol: null,
  decimals: 3,
  is_iso: false,
  symbol_after: true,
};

const meta = (
  code: string,
  symbol: string,
  decimals: number,
  is_iso: boolean,
  symbol_after: boolean,
): DisplayMeta => ({ code, symbol, decimals, is_iso, symbol_after });

test.each<[string, string, DisplayMeta]>([
  ['a served code in another case', 'aud', meta('AUD', 'A$', 2, true, false)],
  ['a served code without a symbol', 'GOLD', meta('GOLD', 'GOLD', 3, false, true)],
  ['an unknown code shaped like an ISO one', 'USD', meta('USD', 'USD', 2, true, false)],
  ['any other unknown code', 'DOGE', meta('DOGE', 'DOGE', 2, false, false)],
])('displayMetaFor resolves %s', (_, code, expected) => {
  expect(displayMetaFor(code, [AUD, GOLD])).toEqual(expected);
});

test.each([
  ['0.001', 'positive'],
  ['-0.001', 'negative'],
  ['0.00', 'neutral'],
])('the tone of %s is %s', (value, tone) => {
  expect(amountTone(value as DecimalString)).toBe(tone);
});
