import { onDestroy } from 'svelte';
import {
  type ApiError,
  call,
  type IsoDate,
  type Transaction,
} from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { useCatalog } from '#lib/stores/catalog.svelte.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { useMetaKeys } from '#lib/stores/meta-keys.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import { actionErrorText } from './actions.ts';
import {
  accountsOf,
  baseOf,
  contentKey,
  type DraftContent,
  draftKey,
  draftOf,
  onSavedLegs,
  type TransactionDraft,
} from './draft.ts';
import { DraftForm } from './form.svelte.ts';
import {
  CONFLICT,
  refreshErrorText,
  type SaveWarning,
  saveErrorText,
  saveWarning,
} from './save-text.ts';
import { answerCopy, KnownCopies } from './server-copy.ts';

/** A transaction that was just saved. */
export interface Saved {
  id: string;
  date: IsoDate;
  /** The accounts it posts to, in leg order. */
  accounts: readonly string[];
  warnings: readonly SaveWarning[];
}

/**
 * The editor of one stored transaction. It holds the copy that its draft
 * started from, and a save names that copy, so the server refuses one built on
 * a transaction that someone has since changed. Create it while a component
 * initialises.
 */
export class StoredEditor {
  readonly form: DraftForm;
  readonly #id: string;
  /** The copy that the draft started from, as the server sent it. */
  #base: Transaction;
  readonly #known: KnownCopies;
  readonly #clean = $derived.by(() => draftKey(draftOf(this.#base)));
  /** Whether the draft differs from that copy. */
  readonly dirty: boolean = $derived.by(() => draftKey(this.form.draft) !== this.#clean);

  #saving = $state(false);
  #reloading = false;
  #acting = $state(false);
  #stale = $state(false);
  #error = $state<string>();
  #warnings = $state.raw<readonly SaveWarning[]>([]);

  readonly #onsaved: (saved: Saved) => void;
  readonly #currencies = useCurrencies();
  readonly #catalog = useCatalog();
  readonly #metaKeys = useMetaKeys();
  readonly #writes = useWriteEpoch();
  readonly #toasts = useToasts();
  #mounted = true;

  /** `onsaved` runs after the pages have been told to reload, even once the editor has closed. */
  constructor(transaction: Transaction, onsaved: (saved: Saved) => void) {
    this.#id = transaction.id;
    this.#base = $state.raw(transaction);
    this.#known = new KnownCopies(transaction);
    this.#onsaved = onsaved;
    this.form = new DraftForm(draftOf(transaction), () => this.#currencies.list);
    onDestroy(() => {
      this.#mounted = false;
    });
  }

  /** The stored transaction, as far as the editor knows. */
  get stored(): Transaction {
    return this.#base;
  }

  /** Whether a save is under way. It owns the draft until the result has been read back. */
  get saving(): boolean {
    return this.#saving;
  }

  /** Whether a delete or reversal is under way. */
  get acting(): boolean {
    return this.#acting;
  }

  /** Whether the stored transaction is no longer the one the draft started from. */
  get stale(): boolean {
    return this.#stale;
  }

  /** What went wrong, if anything. */
  get error(): string | undefined {
    return this.#error ?? this.form.problem;
  }

  /** What the server said about the last save. */
  get warnings(): readonly SaveWarning[] {
    return this.#warnings;
  }

  /** Shows what the server said about a save that this editor did not make. */
  warn(warnings: readonly SaveWarning[]): void {
    this.#warnings = warnings;
  }

  discard(): void {
    // The draft would go back to the copy from before the save.
    if (this.#saving) return;
    this.form.replace(draftOf(this.#base));
    this.#error = undefined;
  }

  /** Discards the draft for the stored transaction as it is now. */
  async reload(): Promise<void> {
    if (this.#saving || this.#reloading) return;
    this.#reloading = true;
    try {
      this.#rebase((await call('get_transaction', { id: this.#id })).value);
      this.#announce();
    } catch (cause) {
      this.#error = `Couldn't reload the transaction: ${asApiError(cause).message}`;
    } finally {
      this.#reloading = false;
    }
  }

  /** Takes a copy that a list has loaded. */
  offer(copy: Transaction): void {
    switch (answerCopy(this.#saving, this.#known.origin(copy), this.dirty)) {
      case 'adopt':
        this.#rebase(copy);
        break;
      case 'mark_stale':
        // A failed refresh after a save has already said why.
        if (!this.#stale) this.#markStale();
        break;
    }
  }

  async save(): Promise<void> {
    if (this.#saving || this.#acting || this.#stale || !this.dirty || this.form.blocked) return;
    this.#error = undefined;
    const content = this.form.read();
    if (content === null) return;
    const submitted = this.form.draft;
    const base = this.#base;
    this.#saving = true;
    this.#warnings = [];
    try {
      const { warnings } = await call('edit_transaction', {
        tx: { id: this.#id, ...content },
        base: baseOf(base),
      });
      this.#warnings = warnings.map((warning) => saveWarning(warning, this.#currencies.list));
    } catch (cause) {
      this.#saving = false;
      this.#fail(asApiError(cause), content.date);
      return;
    }

    const statusError =
      content.reconciliation === base.reconciliation
        ? undefined
        : await call('set_reconciliation', {
            id: this.#id,
            reconciliation: content.reconciliation,
          }).then(() => undefined, asApiError);
    const fresh = await call('get_transaction', { id: this.#id }).then(
      ({ value }) => value,
      asApiError,
    );

    this.#metaKeys.refresh();
    if (fresh instanceof Error) {
      this.#stale = true;
      this.#error = refreshErrorText(fresh, statusError === undefined);
    } else {
      this.#settle(submitted, content, fresh);
      if (statusError !== undefined && !this.#stale) {
        // The draft still asks for the status. What the user typed on already does.
        if (!this.dirty) this.form.change({ reconciliation: content.reconciliation });
        this.#error = saveErrorText(statusError);
      }
    }
    if (statusError !== undefined && !this.#mounted) {
      this.#toasts.pushSticky(
        'error',
        `The transaction on ${content.date} was saved, but its status was not: ${statusError.message}`,
      );
    }
    this.#saving = false;
    this.#announce();
    this.#onsaved({
      id: this.#id,
      date: content.date,
      accounts: accountsOf(content),
      warnings: this.#warnings,
    });
  }

  /**
   * Runs a command on the stored transaction, which no save may overlap: it
   * would change what a reversal negates. `command` returns what to say when it
   * is done. Resolves to whether it went through.
   */
  async act(verb: 'delete' | 'reverse', command: () => Promise<string>): Promise<boolean> {
    if (this.#saving || this.#acting) return false;
    this.#acting = true;
    try {
      this.#toasts.push('success', await command());
    } catch (cause) {
      this.#toasts.push('error', actionErrorText(verb, asApiError(cause)));
      return false;
    } finally {
      this.#acting = false;
    }
    this.#announce();
    return true;
  }

  /** Takes the copy read back after the save of `submitted`, which sent `content`. */
  #settle(submitted: TransactionDraft, content: DraftContent, fresh: Transaction): void {
    if (draftKey(this.form.draft) === draftKey(submitted)) {
      this.#rebase(fresh);
    } else if (contentKey(baseOf(fresh)) === contentKey(content)) {
      // The user typed on. Their draft now builds on what was saved.
      this.#known.record(fresh);
      this.#base = fresh;
      this.form.change(onSavedLegs(this.form.draft, submitted, fresh));
    } else {
      // Someone else saved in between. As the base, their copy would let the
      // next save overwrite it.
      this.#markStale();
    }
  }

  #rebase(copy: Transaction): void {
    this.#known.record(copy);
    this.#base = copy;
    this.form.replace(draftOf(copy));
    this.#stale = false;
    this.#error = undefined;
  }

  #markStale(): void {
    this.#stale = true;
    this.#error = CONFLICT;
  }

  #fail(cause: ApiError, date: IsoDate): void {
    this.#stale = cause.error.kind === 'conflict';
    this.#error = saveErrorText(cause);
    // The draft went with the editor, so say what was lost.
    if (!this.#mounted) {
      const why = this.#stale ? 'someone else changed it first' : cause.message;
      this.#toasts.pushSticky(
        'error',
        `Your edit of the transaction on ${date} was not saved: ${why}`,
      );
    }
  }

  /** Has every page load the ledger again. */
  #announce(): void {
    this.#catalog.refresh();
    this.#writes.bump();
  }
}
