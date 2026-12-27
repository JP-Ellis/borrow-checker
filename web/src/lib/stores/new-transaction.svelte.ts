import { createContext } from 'svelte';
import type { AccountRef } from '#lib/api/generated/contract.ts';

/** The new-transaction overlay's opener, for the shell and any page. */
export class NewTransactionStore {
  #seed = $state.raw<{ readonly account: AccountRef | null } | null>(null);

  /** What the open overlay starts from; `null` while it is closed. */
  get seed(): { readonly account: AccountRef | null } | null {
    return this.#seed;
  }

  /** Opens it with the first leg on `account`. An open one keeps its draft. */
  open(account: AccountRef | null = null): void {
    this.#seed ??= { account };
  }

  close(): void {
    this.#seed = null;
  }
}

export const [useNewTransaction, provideNewTransaction] = createContext<NewTransactionStore>();
