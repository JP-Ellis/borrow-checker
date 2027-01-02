import {
  type AccountDetail,
  type AccountPatchDto,
  type AccountType,
  type ApiError,
  type CreateAccountArgs,
  call,
  type Warning,
} from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { type AccountEdit, isDirty, type RowError, rebased } from './edits.ts';
import {
  type AccountFields,
  BLANK_FIELDS,
  changeOf,
  createArgs,
  editedSince,
  type Money,
} from './fields.ts';
import { newParents, type PlacedAccount, treeOrder } from './tree-order.ts';

export interface NewAccount {
  /** Never an account's id. */
  key: string;
  fields: AccountFields;
  /** Why the last save failed. */
  error?: RowError | undefined;
  /** What a save sent, when no answer to it came, and the accounts before it. */
  unanswered?: { fields: AccountFields; known: ReadonlySet<string> } | undefined;
}

interface Effects {
  /** Runs after a save, whether or not every write in it succeeded. */
  written: () => void;
  /** Runs for each write that failed. */
  failed: (message: string) => void;
  /** Runs for each edit that was saved with warnings. */
  warned: (warnings: readonly Warning[]) => void;
}

type Edits = Readonly<Record<string, AccountEdit>>;

/**
 * The staged edits of the accounts table. Only what the user changed is held,
 * so a reload of the list keeps every edit. A write that fails stays staged,
 * and so does whatever is typed while a save runs.
 */
export class AccountDrafts {
  readonly #loaded: () => readonly AccountDetail[];
  readonly #money: () => Money;
  readonly #effects: Effects;
  /** Turns a reload that brings nothing new into no change. */
  readonly #lastLoad = $derived.by(() => this.#loaded());
  /** The saved accounts. A save applies its replies here until the next load. */
  #stored = $derived(this.#lastLoad);
  #staged = $state.raw<Edits>({});
  #added = $state.raw<readonly NewAccount[]>([]);
  #saving = $state(false);
  #nextKey = 0;

  constructor(loaded: () => readonly AccountDetail[], money: () => Money, effects: Effects) {
    this.#loaded = loaded;
    this.#money = money;
    this.#effects = effects;
  }

  /** The new accounts whose save got no answer and which the list now holds. */
  readonly #landed: ReadonlyMap<string, AccountDetail> = $derived(
    new Map(
      this.#added.flatMap(({ key, unanswered }) => {
        const found =
          unanswered &&
          this.#stored.find(
            ({ id, name, parent_id }) =>
              !unanswered.known.has(id) &&
              name === unanswered.fields.name.trim() &&
              parent_id === unanswered.fields.parent_id,
          );
        return found ? [[key, found] as const] : [];
      }),
    ),
  );

  readonly #edits: Edits = $derived({
    ...Object.fromEntries(
      this.#added.flatMap(({ key, fields, unanswered }) => {
        const base = this.#landed.get(key);
        if (base === undefined || unanswered === undefined) return [];
        return [[base.id, { base, fields: editedSince(unanswered.fields, fields) }]];
      }),
    ),
    ...this.#staged,
  });

  /** The new accounts, oldest first. */
  readonly added: readonly NewAccount[] = $derived(
    this.#added.filter(({ key }) => !this.#landed.has(key)),
  );

  readonly #order: readonly PlacedAccount[] = $derived(treeOrder(this.#stored));

  /** The saved accounts in tree order, then any that went while being edited. */
  readonly rows: readonly PlacedAccount[] = $derived([
    ...this.#order,
    ...Object.values(this.#edits)
      .filter(
        ({ base, fields }) =>
          !this.#stored.some(({ id }) => id === base.id) && isDirty(base, fields, this.#money()),
      )
      .map(({ base }) => ({ depth: 0, account: base })),
  ]);

  /** How many rows are not saved. */
  readonly count: number = $derived(
    this.added.length +
      this.rows.filter(({ account }) => {
        const edit = this.#edits[account.id];
        if (edit === undefined) return false;
        const { base, fields } = rebased(account, edit, this.#money());
        return isDirty(base, fields, this.#money());
      }).length,
  );

  /** The saved accounts, for the parent pickers. */
  get accounts(): readonly AccountDetail[] {
    return this.#stored;
  }

  get money(): Money {
    return this.#money();
  }

  get saving(): boolean {
    return this.#saving;
  }

  /** The staged edit of the account `id`, for `rebased`. */
  editOf(id: string): AccountEdit | undefined {
    return this.#edits[id];
  }

  // MARK: Editing

  edit(account: AccountDetail, fields: Partial<AccountFields>): void {
    this.#settle();
    const edit = rebased(account, this.#staged[account.id], this.#money());
    this.#stage(account.id, { ...edit, fields: { ...edit.fields, ...fields } });
  }

  /** Adds a new row. A parent that cannot take one is dropped. */
  add(type: AccountType | null = null, parent: string | null = null): void {
    const key = `new-${this.#nextKey++}`;
    this.#added = [...this.#added, { key, fields: { ...BLANK_FIELDS, account_type: type } }];
    if (parent !== null) this.setParent(key, parent);
  }

  editNew(key: string, fields: Partial<AccountFields>): void {
    this.#updateNew(key, (row) => ({ ...row, fields: { ...row.fields, ...fields } }));
  }

  /**
   * Moves a new account under `id`, whose type it takes. The top level keeps
   * the type it had, as does an account that cannot take a child.
   */
  setParent(key: string, id: string | null): void {
    const parent = newParents(this.#stored, null).find((account) => account.id === id);
    this.editNew(key, {
      parent_id: parent?.id ?? null,
      ...(parent && { account_type: parent.account_type }),
    });
  }

  discard(): void {
    this.#staged = {};
    this.#added = [];
  }

  /** Replaces the row of `account` with what the server holds, edits included. */
  async reload({ id }: AccountDetail): Promise<void> {
    this.#settle();
    await call('get_account_detail', { id }).then(
      ({ value }) => {
        this.#replace(value);
        this.#unstage(id);
      },
      (cause: unknown) =>
        this.#failEdit(id, {
          message: `the account did not reload: ${asApiError(cause).message}`,
          conflict: true,
        }),
    );
  }

  // MARK: Saving

  /**
   * Writes every staged row that can be sent, new accounts first, unless a save
   * is running. A row that holds refused text, or lacks a required field, stays
   * as it is.
   */
  async save(): Promise<void> {
    if (this.#saving) return;
    this.#settle();
    const money = this.#money();
    const creates = this.#added.flatMap((row) => {
      const args = createArgs(row.fields, money);
      return args === null ? [] : [{ row, args }];
    });
    const updates = this.rows.flatMap(({ account }) => {
      const edit = rebased(account, this.#staged[account.id], money);
      const change = changeOf(edit.base, edit.fields, money);
      return change.state === 'ready' ? [{ edit, patch: change.patch }] : [];
    });
    if (creates.length === 0 && updates.length === 0) return;
    this.#saving = true;
    // What was sent must be what is staged, to tell later typing apart.
    for (const { edit } of updates) this.#stage(edit.base.id, edit);
    for (const { row, args } of creates) await this.#create(row, args);
    for (const { edit, patch } of updates) await this.#update(edit, patch);
    this.#saving = false;
    this.#effects.written();
  }

  async #create({ key, fields: sent }: NewAccount, args: CreateAccountArgs): Promise<void> {
    const known = new Set(this.#stored.map(({ id }) => id));
    await call('create_account', args).then(
      ({ value }) => {
        const now = this.#added.find((row) => row.key === key)?.fields ?? sent;
        this.#added = this.#added.filter((row) => row.key !== key);
        // A reload during the save can have listed it already.
        this.#stored = [...this.#stored.filter(({ id }) => id !== value.id), value];
        this.#keepLater(value, sent, now);
      },
      (cause: unknown) => {
        const error = asApiError(cause);
        this.#updateNew(key, (row) => ({
          ...row,
          error: this.#fail(args.name, 'created', error),
          unanswered: error.mayHaveRun
            ? { fields: sent, known: row.unanswered?.known ?? known }
            : row.unanswered,
        }));
      },
    );
  }

  async #update({ base, fields: sent }: AccountEdit, patch: AccountPatchDto): Promise<void> {
    const { id, event_count: expected_events } = base;
    await call('update_account', { id, expected_events, patch }).then(
      ({ value, warnings }) => {
        const now = this.#staged[id]?.fields ?? {};
        this.#replace(value);
        this.#keepLater(value, sent, now);
        if (warnings.length > 0) this.#effects.warned(warnings);
      },
      (cause: unknown) => {
        const error = asApiError(cause);
        const edit = this.#staged[id];
        if (edit === undefined) return;
        this.#stage(id, {
          ...edit,
          error: this.#fail(base.path, 'changed', error),
          unanswered: error.mayHaveRun ? sent : edit.unanswered,
        });
      },
    );
  }

  /** Stages what was typed into the row of `account` after `sent` went out. */
  #keepLater(
    account: AccountDetail,
    sent: Partial<AccountFields>,
    now: Partial<AccountFields>,
  ): void {
    const later = editedSince(sent, now);
    if (Object.keys(later).length === 0) this.#unstage(account.id);
    else this.#stage(account.id, { base: account, fields: later });
  }

  #fail(name: string, done: string, { message: text, mayHaveRun, error }: ApiError): RowError {
    const message = mayHaveRun ? `no answer came, so it may have been ${done}: ${text}` : text;
    this.#effects.failed(`${name}: ${message}`);
    return { message, conflict: error.kind === 'conflict' };
  }

  // MARK: Rows

  /** Turns each new account that landed into the edits typed since. */
  #settle(): void {
    if (this.#landed.size === 0) return;
    const { added } = this;
    this.#staged = this.#edits;
    this.#added = added;
  }

  #replace(account: AccountDetail): void {
    this.#stored = this.#stored.map((stored) => (stored.id === account.id ? account : stored));
  }

  #stage(id: string, edit: AccountEdit): void {
    this.#staged = { ...this.#staged, [id]: edit };
  }

  #unstage(id: string): void {
    this.#staged = Object.fromEntries(Object.entries(this.#staged).filter(([key]) => key !== id));
  }

  #failEdit(id: string, error: RowError): void {
    const edit = this.#staged[id];
    if (edit !== undefined) this.#stage(id, { ...edit, error });
  }

  #updateNew(key: string, update: (row: NewAccount) => NewAccount): void {
    this.#added = this.#added.map((row) => (row.key === key ? update(row) : row));
  }
}
