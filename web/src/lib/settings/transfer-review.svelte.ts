import { SvelteSet } from 'svelte/reactivity';
import { type ApiError, call, type TransferSuggestion } from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import type { ToastStore } from '#lib/stores/toasts.svelte.ts';

interface Effects {
  /** Runs when the ledger changed, or may have. */
  changed: () => void;
  /** Runs for each merge that did not happen, or may not have. */
  failed: (message: string) => void;
  toasts: Pick<ToastStore, 'push' | 'pushSticky'>;
}

/** Names a suggestion by its two transactions. */
export const pairKey = ({ debit, credit }: TransferSuggestion): string => `${debit} ${credit}`;

/** The part of a `TransferReview` that a component draws and drives. */
export type Review = Pick<TransferReview, 'pairs' | 'merging' | 'message' | 'dismiss' | 'merge'>;

/** The suggested transfers under review. One merge runs at a time. */
export class TransferReview {
  readonly #loaded: () => readonly TransferSuggestion[] | undefined;
  /** Turns a reload that brings nothing new into no change. */
  readonly #lastLoad = $derived.by(() => this.#loaded());
  /** A merged pair leaves this list at once, before the next load. */
  #list = $derived(this.#lastLoad);
  readonly #dismissed = new SvelteSet<string>();
  #merging = $state<string | null>(null);
  #message = $state<string | null>(null);
  readonly #effects: Effects;

  constructor(loaded: () => readonly TransferSuggestion[] | undefined, effects: Effects) {
    this.#loaded = loaded;
    this.#effects = effects;
  }

  /** The pairs that are not dismissed. `undefined` until they load. */
  get pairs(): readonly TransferSuggestion[] | undefined {
    return this.#list?.filter((pair) => !this.#dismissed.has(pairKey(pair)));
  }

  /** The key of the pair whose merge is running. */
  get merging(): string | null {
    return this.#merging;
  }

  /** Why the last merge did not happen, or may not have. */
  get message(): string | null {
    return this.#message;
  }

  /** Hides a pair until `reset`. The server does not hear of it. */
  dismiss(pair: TransferSuggestion): void {
    this.#dismissed.add(pairKey(pair));
  }

  /** Shows the dismissed pairs again and drops the message. */
  reset(): void {
    this.#dismissed.clear();
    this.#message = null;
  }

  /**
   * Merges a pair that is still as shown. The server merges whatever the two
   * transactions hold now, so this asks for the suggestions again first.
   */
  async merge(pair: TransferSuggestion): Promise<void> {
    if (this.#merging !== null) return;
    this.#merging = pairKey(pair);
    this.#message = null;
    try {
      if (await this.#unchanged(pair)) await this.#write(pair);
    } finally {
      this.#merging = null;
    }
  }

  async #unchanged(pair: TransferSuggestion): Promise<boolean> {
    let fresh: readonly TransferSuggestion[];
    try {
      fresh = (await call('suggest_transfers')).value;
    } catch (cause) {
      this.#fail(
        `Nothing was merged, because the pair could not be checked: ${asApiError(cause).message}`,
      );
      return false;
    }
    const now = fresh.find((other) => pairKey(other) === pairKey(pair));
    if (JSON.stringify(now) === JSON.stringify(pair)) return true;
    this.#list = fresh;
    const { debit_account, credit_account } = pair;
    this.#fail(
      now === undefined
        ? `Nothing was merged: the transfer from ${debit_account} to ${credit_account} is no longer suggested.`
        : `Nothing was merged: the transfer from ${debit_account} to ${credit_account} has changed. Check it again.`,
    );
    this.#effects.changed();
    return false;
  }

  async #write(pair: TransferSuggestion): Promise<void> {
    const { toasts, changed } = this.#effects;
    try {
      const { warnings } = await call('merge_transactions', {
        survivor: pair.debit,
        absorbed: pair.credit,
        flag: false,
      });
      this.#list = this.#list?.filter((other) => pairKey(other) !== pairKey(pair));
      const undo = this.#undoAction(pair.debit);
      if (warnings.length === 0) toasts.push('success', 'Transactions merged.', undo);
      else {
        const lines = warnings.map(({ message }) => message);
        toasts.pushSticky('warn', ['Transactions merged with warnings', ...lines].join('\n'), undo);
      }
    } catch (cause) {
      this.#fail(
        failureText(
          'Merge',
          asApiError(cause),
          'the two transactions may have been merged. Check the list before you merge them again',
        ),
      );
    }
    changed();
  }

  /** An Undo that runs once. The toast that holds it outlives the page. */
  #undoAction(survivor: string) {
    let pressed = false;
    return {
      label: 'Undo',
      onActivate: () => {
        if (pressed) return;
        pressed = true;
        void this.#undo(survivor);
      },
    };
  }

  async #undo(survivor: string): Promise<void> {
    const { toasts, changed } = this.#effects;
    try {
      await call('unmerge_transaction', { transaction: survivor });
      toasts.push('success', 'Merge undone.');
    } catch (cause) {
      const text = failureText(
        'Undo',
        asApiError(cause),
        'the merge may have been undone. Check the transactions before you try again',
      );
      toasts.pushSticky('error', text, this.#undoAction(survivor));
    }
    changed();
  }

  #fail(text: string): void {
    this.#message = text;
    this.#effects.failed(text);
  }
}

function failureText(action: string, { message, mayHaveRun }: ApiError, outcome: string): string {
  return mayHaveRun
    ? `No answer came (${message}), so ${outcome}.`
    : `${action} failed: ${message}`;
}
