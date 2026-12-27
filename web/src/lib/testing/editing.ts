/** What the transaction editor needs around it, for tests and QA pages. */
import type {
  AccountNode,
  CommodityInfo,
  MetaKeyDefDto,
  Transaction,
} from '#lib/api/generated/contract.ts';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideMetaKeys } from '#lib/stores/meta-keys.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import { assetNode } from './accounts.ts';

function commodity(code: string, symbol: string | null, decimals = 2): CommodityInfo {
  return {
    id: code,
    code,
    symbol,
    aliases: [],
    decimals,
    is_iso: symbol !== null,
    symbol_after: false,
  };
}

/** Two currencies and a share. */
export const COMMODITIES: readonly CommodityInfo[] = [
  commodity('AUD', 'A$'),
  commodity('USD', 'US$'),
  commodity('ACME', null, 0),
];

export const META_KEYS: readonly MetaKeyDefDto[] = [
  { key: 'payee', ty: 'text' },
  { key: 'invoice', ty: 'number' },
  { key: 'offset', ty: 'account' },
];

/** Sets every context the editor reads, and returns the two that it writes to. */
export function provideEditing(): { toasts: ToastStore; writes: WriteEpoch } {
  const toasts = new ToastStore();
  const writes = new WriteEpoch();
  provideCurrencies({ list: COMMODITIES, refresh: () => {} });
  provideMetaKeys({ list: META_KEYS, add: () => {}, refresh: () => {} });
  provideCatalog({ snapshot: null, failed: false, refresh: () => {} });
  provideToasts(toasts);
  provideWriteEpoch(writes);
  return { toasts, writes };
}

/** An account for each name that `transactions` post to, with the name as its id. */
export function accountsOf(transactions: readonly Transaction[]): AccountNode[] {
  const names = transactions.flatMap(({ postings }) => postings.map(({ account }) => account.name));
  return [...new Set(names)].sort().map((name) => assetNode(name, { id: name }));
}
