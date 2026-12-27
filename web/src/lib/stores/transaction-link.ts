import { createContext } from 'svelte';
import type { Saved } from '#lib/transactions/editor.svelte.ts';
import type { SaveWarning } from '#lib/transactions/save-text.ts';
import { transactionLinkState } from '#lib/url-state.ts';
import type { FilterStore } from './filter.svelte.ts';
import type { ToastAction } from './toasts.svelte.ts';

/**
 * Opens a saved transaction in a register, from any page. The URL names the
 * transaction, and what its save raised waits here for the row.
 */
export class TransactionLink {
  readonly #filter: FilterStore;
  #waiting: { id: string; warnings: readonly SaveWarning[] } | undefined;

  constructor(filter: FilterStore) {
    this.#filter = filter;
  }

  /** The button that opens `saved` in the register of its first leg's account. */
  view(saved: Saved): ToastAction | undefined {
    const { id, date, accounts, warnings } = saved;
    const [account] = accounts;
    if (account === undefined) return undefined;
    return {
      label: 'View',
      onActivate: () => {
        this.#waiting = { id, warnings };
        const state = transactionLinkState(this.#filter.current, id, date);
        this.#filter.open(`/accounts/${account}`, state, 'push');
      },
    };
  }

  /** Hands over what the save of `id` raised, once. */
  take(id: string): readonly SaveWarning[] {
    if (this.#waiting?.id !== id) return [];
    const { warnings } = this.#waiting;
    this.#waiting = undefined;
    return warnings;
  }
}

export const [useTransactionLink, provideTransactionLink] = createContext<TransactionLink>();
