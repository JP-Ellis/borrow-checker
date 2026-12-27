import {
  type ApiError,
  type CommodityInfo,
  type CommodityPatch,
  call,
} from '#lib/api/generated/contract.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { type Conflict, firstConflict } from '#lib/wasm.ts';
import { changes, patched, withoutAlias } from './commodities.ts';

export interface CurrencyRow {
  /** The commodity's id, or a key of its own for a new row. */
  key: string;
  /** The commodity with its staged edits. */
  info: CommodityInfo;
  isNew: boolean;
  /** Whether Save will delete it. */
  deleted: boolean;
}

interface NewRow {
  key: string;
  info: CommodityInfo;
  /** Whether a save of this row got no answer, so the list may hold it. */
  unanswered: boolean;
}

interface Effects {
  /** Runs after a save, whether or not every write in it succeeded. */
  written: () => void;
  /** Runs for each write that failed. */
  failed: (message: string) => void;
}

const BLANK: CommodityInfo = {
  id: '',
  code: '',
  symbol: null,
  aliases: [],
  decimals: 2,
  is_iso: true,
  symbol_after: false,
  name: null,
  exchange: null,
  description: null,
  active_from: null,
  active_until: null,
};

/**
 * The staged edits of the currency registry. Only what the user changed is
 * held, so a reload of the list keeps every edit, and a save leaves alone what
 * the form does not show. A write that fails stays staged, but a refused
 * delete is dropped.
 */
export class CurrencyDrafts {
  readonly #loaded: () => readonly CommodityInfo[];
  /** Turns a reload that brings nothing new into no change. */
  readonly #lastLoad = $derived.by(() => this.#loaded());
  /** The registry. A save applies its replies here until the next load. */
  #stored = $derived(this.#lastLoad);
  #patches = $state.raw<Readonly<Record<string, CommodityPatch>>>({});
  #deleted = $state.raw<ReadonlySet<string>>(new Set());
  #added = $state.raw<readonly NewRow[]>([]);
  #saving = $state(false);
  #failures = $state.raw<readonly string[]>([]);
  #nextKey = 0;
  readonly #effects: Effects;

  constructor(loaded: () => readonly CommodityInfo[], effects: Effects) {
    this.#loaded = loaded;
    this.#effects = effects;
  }

  readonly rows: readonly CurrencyRow[] = $derived([
    ...this.#stored.map((stored) => ({
      key: stored.id,
      info: patched(stored, this.#patches[stored.id] ?? {}),
      isNew: false,
      deleted: this.#deleted.has(stored.id),
    })),
    ...this.#added
      .filter(({ info, unanswered }) => !unanswered || !this.#holds(info.code))
      .map(({ key, info }) => ({ key, info, isNew: true, deleted: false })),
  ]);

  /** How many rows Save would write. */
  readonly count: number = $derived(
    this.rows.filter(({ key, isNew, deleted }) => isNew || deleted || this.#change(key) !== null)
      .length,
  );

  /** What stops Save. */
  readonly conflict: Conflict | null = $derived(
    firstConflict(this.rows.filter(({ deleted }) => !deleted).map(({ info }) => info)),
  );

  get saving(): boolean {
    return this.#saving;
  }

  /** Why each failed write of the last save failed. */
  get failures(): readonly string[] {
    return this.#failures;
  }

  add(): void {
    const key = `new-${this.#nextKey++}`;
    this.#added = [...this.#added, { key, info: BLANK, unanswered: false }];
  }

  /** Sets the code of a new row. A stored code never changes. */
  setCode(key: string, code: string): void {
    this.#editNew(key, (info) => ({ ...info, code }));
  }

  edit({ key, isNew }: CurrencyRow, fields: CommodityPatch): void {
    if (isNew) this.#editNew(key, (info) => patched(info, fields));
    else this.#patches = { ...this.#patches, [key]: { ...this.#patches[key], ...fields } };
  }

  addAlias(row: CurrencyRow, alias: string): void {
    const staged = row.isNew ? [] : (this.#patches[row.key]?.add_aliases ?? []);
    this.edit(row, { add_aliases: [...staged, alias] });
  }

  removeAlias(row: CurrencyRow, alias: string): void {
    const stored = this.#stored.find(({ id }) => id === row.key);
    if (stored === undefined) this.edit(row, { remove_aliases: [alias] });
    else this.edit(row, withoutAlias(stored, this.#patches[row.key] ?? {}, alias));
  }

  /** Stages a stored currency for deletion, and drops a new one at once. */
  remove({ key, isNew }: CurrencyRow): void {
    if (isNew) this.#dropNew(key);
    else this.#deleted = new Set([...this.#deleted, key]);
  }

  restore({ key }: CurrencyRow): void {
    this.#deleted = new Set([...this.#deleted].filter((id) => id !== key));
  }

  discard(): void {
    this.#patches = {};
    this.#deleted = new Set();
    this.#added = [];
    this.#failures = [];
  }

  /** Writes the staged edits, deletions first, unless a save is running. */
  async save(): Promise<void> {
    if (this.#saving || this.count === 0 || this.conflict !== null) return;
    this.#saving = true;
    this.#failures = [];
    const { rows } = this;
    // A new row the list turned out to hold must not come back later.
    this.#added = this.#added.filter(({ key }) => rows.some((row) => row.key === key));
    for (const row of rows.filter(({ deleted }) => deleted)) await this.#delete(row);
    for (const row of rows.filter(({ deleted }) => !deleted)) {
      const patch = this.#change(row.key);
      if (row.isNew) await this.#create(row);
      else if (patch !== null) await this.#patch(row, patch);
    }
    this.#saving = false;
    this.#effects.written();
  }

  async #delete(row: CurrencyRow): Promise<void> {
    const { key: id, info } = row;
    await call('delete_currency', { id }).then(
      () => {
        this.#stored = this.#stored.filter((stored) => stored.id !== id);
        this.#dropPatch(id);
      },
      (cause: unknown) => this.#fail(info.code, 'deleted', asApiError(cause)),
    );
    this.restore(row);
  }

  async #create({ key, info }: CurrencyRow): Promise<void> {
    const code = typedCode(info.code);
    await call('create_currency', { info: { ...info, code } }).then(
      ({ value }) => {
        this.#stored = [...this.#stored, value];
        this.#dropNew(key);
      },
      (cause: unknown) => {
        const error = asApiError(cause);
        this.#added = this.#added.map((row) =>
          row.key === key ? { ...row, unanswered: error.mayHaveRun } : row,
        );
        this.#fail(code === '' ? 'the new currency' : code, 'created', error);
      },
    );
  }

  async #patch({ key: id, info }: CurrencyRow, patch: CommodityPatch): Promise<void> {
    await call('patch_commodity', { id, patch }).then(
      ({ value }) => {
        this.#stored = this.#stored.map((stored) => (stored.id === id ? value : stored));
        this.#dropPatch(id);
      },
      (cause: unknown) => this.#fail(info.code, 'changed', asApiError(cause)),
    );
  }

  #fail(code: string, done: string, { message, mayHaveRun }: ApiError): void {
    const text = mayHaveRun
      ? `${code}: no answer came, so it may have been ${done}: ${message}`
      : `${code}: ${message}`;
    this.#failures = [...this.#failures, text];
    this.#effects.failed(text);
  }

  /** What Save would send for the stored commodity `id`. */
  #change(id: string): CommodityPatch | null {
    const stored = this.#stored.find((info) => info.id === id);
    const patch = this.#patches[id];
    return stored === undefined || patch === undefined ? null : changes(stored, patch);
  }

  #holds(code: string): boolean {
    return this.#stored.some((stored) => stored.code === typedCode(code));
  }

  #editNew(key: string, edit: (info: CommodityInfo) => CommodityInfo): void {
    this.#added = this.#added.map((row) =>
      row.key === key ? { ...row, info: edit(row.info) } : row,
    );
  }

  #dropNew(key: string): void {
    this.#added = this.#added.filter((row) => row.key !== key);
  }

  #dropPatch(id: string): void {
    this.#patches = Object.fromEntries(Object.entries(this.#patches).filter(([key]) => key !== id));
  }
}

/** A code as Save sends it: the capitals its box shows, with no outer spaces. */
function typedCode(code: string): string {
  return code.trim().toUpperCase();
}
