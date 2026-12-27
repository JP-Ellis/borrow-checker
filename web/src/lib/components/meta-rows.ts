/** The metadata editor's rows, and the entries they save. */
import type { MetaEntryDto, MetaKeyDefDto, MetaTypeDto } from '#lib/api/generated/contract.ts';
import { type MetaDraft, type SettledMeta, seedMeta, settleMeta } from '#lib/wasm.ts';

/**
 * One row. An untouched row has only its `source`, and saves it unchanged. One
 * the user added has only a `draft`.
 */
export type MetaRow = {
  /** Unique in its list. Keys are not, since a key can repeat. */
  uid: number;
  /**
   * What the account box holds while it differs from the chosen account's name.
   * `emitRows` does not see it, so a form with one must refuse to save.
   */
  typed?: string;
} & ({ source: MetaEntryDto; draft: MetaDraft | null } | { source: null; draft: MetaDraft });

/** One untouched row per entry. */
export function rowsFromEntries(entries: readonly MetaEntryDto[]): MetaRow[] {
  return entries.map((source, uid) => ({ uid, source, draft: null }));
}

/** The entries to save, without the rows that have no value or no usable key. */
export function emitRows(rows: readonly MetaRow[]): MetaEntryDto[] {
  return rows
    .map((row) => (row.draft === null ? row.source : settled(row)?.entry))
    .filter((entry) => entry != null);
}

/** What the row's draft reads as, or `null` for an untouched row. */
export function settled({ source, draft }: MetaRow): SettledMeta | null {
  return draft === null ? null : settleMeta(draft, source?.mismatched ?? false);
}

/** The key as the row shows it. */
export function rowKey(row: MetaRow): string {
  return (row.draft ?? row.source)?.key ?? '';
}

/** Whether the row holds neither a key nor a value. */
export function isEmpty(row: MetaRow): boolean {
  return rowKey(row).trim() === '' && settled(row)?.blank === true;
}

/** The type `key` is registered with, in any case. */
export function registeredType(
  keys: readonly MetaKeyDefDto[],
  key: string,
): MetaTypeDto | undefined {
  const wanted = normaliseKey(key);
  return keys.find((def) => def.key === wanted)?.ty;
}

/** `key` as the server stores it. Only ASCII letters change. */
export function normaliseKey(key: string): string {
  return key.replace(/[A-Z]/g, (letter) => letter.toLowerCase());
}

// MARK: Presentation

/** How a row shows its value. */
export type RowKind =
  /** The control for `ty`. */
  | { kind: 'typed'; ty: MetaTypeDto }
  /** One text box: at its last write, the stored value did not fit `ty`. */
  | { kind: 'mismatched'; ty: MetaTypeDto }
  /** The frozen path of a deleted account, and a picker to replace it. */
  | { kind: 'tombstone' }
  /** Read-only text: the key's type is unknown. */
  | { kind: 'untyped' };

export function classify(row: MetaRow, keys: readonly MetaKeyDefDto[]): RowKind {
  const ty = registeredType(keys, rowKey(row));
  if (ty === undefined) {
    // A new key takes the type picked with it.
    return row.draft === null ? { kind: 'untyped' } : { kind: 'typed', ty: row.draft.ty };
  }
  if (row.source?.mismatched) return { kind: 'mismatched', ty };
  const deleted = ty === 'account' && row.source !== null && 'text' in row.source.value;
  // Picking an account replaces the frozen path.
  return deleted && !row.draft?.account_id ? { kind: 'tombstone' } : { kind: 'typed', ty };
}

// MARK: The list

/**
 * `rows` with a blank row below the row `below`, or at the end. A blank amount
 * starts in `defaultCommodity`.
 */
export function insertBlank(
  rows: readonly MetaRow[],
  defaultCommodity: string,
  below?: number,
): { rows: MetaRow[]; uid: number } {
  const uid = Math.max(-1, ...rows.map((row) => row.uid)) + 1;
  const blank: MetaRow = { uid, source: null, draft: seedMeta(null, [], defaultCommodity) };
  const above = rows.findIndex((row) => row.uid === below);
  return { rows: rows.toSpliced(above === -1 ? rows.length : above + 1, 0, blank), uid };
}

/** `rows` with the row `uid` one place up or down, or `null` when it cannot move. */
export function moveRow(rows: readonly MetaRow[], uid: number, up: boolean): MetaRow[] | null {
  const from = rows.findIndex((row) => row.uid === uid);
  const row = rows[from];
  const to = up ? from - 1 : from + 1;
  if (row === undefined || to < 0 || to >= rows.length) return null;
  return rows.toSpliced(from, 1).toSpliced(to, 0, row);
}

// MARK: Entries

/** The first text under `key`, which an entry that needs repair also holds. */
export function firstText(entries: readonly MetaEntryDto[], key: string): string | undefined {
  for (const entry of entries) {
    if (entry.key === key && 'text' in entry.value) return entry.value.text;
  }
  return undefined;
}
