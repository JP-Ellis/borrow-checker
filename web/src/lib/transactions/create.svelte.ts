import { onDestroy } from 'svelte';
import { ApiError, call } from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { useCatalog } from '#lib/stores/catalog.svelte.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { useMetaKeys } from '#lib/stores/meta-keys.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import { accountsOf, creationOf, type TransactionDraft } from './draft.ts';
import type { Saved } from './editor.svelte.ts';
import { DraftForm } from './form.svelte.ts';
import { createErrorText, lostDraftText, saveWarning } from './save-text.ts';

/**
 * The editor of a transaction that is not stored yet. It creates at most one:
 * a save does nothing while another is under way, or once one has gone through.
 * Create it while a component initialises.
 */
export class NewEditor {
  readonly form: DraftForm;
  #state = $state<'open' | 'saving' | 'saved'>('open');
  #error = $state<string>();

  readonly #onsaved: (saved: Saved) => void;
  readonly #currencies = useCurrencies();
  readonly #catalog = useCatalog();
  readonly #metaKeys = useMetaKeys();
  readonly #writes = useWriteEpoch();
  readonly #toasts = useToasts();
  #mounted = true;

  /** `onsaved` runs after the pages have been told to reload, even once the editor has closed. */
  constructor(draft: TransactionDraft, onsaved: (saved: Saved) => void) {
    this.form = new DraftForm(draft, () => this.#currencies.list);
    this.#onsaved = onsaved;
    onDestroy(() => {
      this.#mounted = false;
    });
  }

  /** Whether a save is under way. */
  get saving(): boolean {
    return this.#state === 'saving';
  }

  /** What went wrong, if anything. */
  get error(): string | undefined {
    return this.#error ?? this.form.problem;
  }

  /** Resolves to whether the transaction was created. */
  async save(): Promise<boolean> {
    if (this.#state !== 'open' || this.form.blocked) return false;
    this.#error = undefined;
    const content = this.form.read();
    if (content === null) return false;
    this.#state = 'saving';
    const reply = await call('create_transaction', { tx: creationOf(content) }).catch(asApiError);
    if (reply instanceof ApiError) {
      this.#state = 'open';
      this.#error = createErrorText(reply);
      // The draft went with the editor, so say what was lost.
      if (!this.#mounted) this.#toasts.pushSticky('error', lostDraftText(reply, content.date));
      // It then shows in the register, where the message sends the user.
      if (reply.mayHaveRun) this.#announce();
      return false;
    }
    this.#state = 'saved';
    this.#announce();
    this.#onsaved({
      id: reply.value.id,
      date: content.date,
      accounts: accountsOf(content),
      warnings: reply.warnings.map((warning) => saveWarning(warning, this.#currencies.list)),
    });
    return true;
  }

  /** Has every page load the ledger again. */
  #announce(): void {
    this.#metaKeys.refresh();
    this.#catalog.refresh();
    this.#writes.bump();
  }
}
