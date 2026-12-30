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
import { provideSignIn } from '#lib/stores/sign-in.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import { assetNode } from './accounts.ts';
import { commodity, metaKey } from './definitions.ts';

/** Two currencies and a share. */
export const COMMODITIES: readonly CommodityInfo[] = [
  commodity('AUD', 'A$'),
  commodity('USD', 'US$'),
  commodity('ACME', null, { decimals: 0 }),
];

export const META_KEYS: readonly MetaKeyDefDto[] = [
  metaKey('payee', 'text'),
  metaKey('invoice', 'number'),
  metaKey('offset', 'account'),
];

/** Sets every context the editor reads, and returns the two that it writes to. */
export function provideEditing(): { toasts: ToastStore; writes: WriteEpoch } {
  const toasts = new ToastStore();
  const writes = new WriteEpoch();
  provideCurrencies({ list: COMMODITIES, refresh: () => {} });
  provideMetaKeys({ list: META_KEYS, add: () => {}, refresh: () => {} });
  provideCatalog({ snapshot: null, failed: false, refresh: () => {} });
  provideToasts(toasts);
  provideSignIn({ lapsed: false, href: '/auth/login' });
  provideWriteEpoch(writes);
  return { toasts, writes };
}

/** An account for each name that `transactions` post to, with the name as its id. */
export function accountsOf(transactions: readonly Transaction[]): AccountNode[] {
  const names = transactions.flatMap(({ postings }) => postings.map(({ account }) => account.name));
  return [...new Set(names)].sort().map((name) => assetNode(name, { id: name }));
}
