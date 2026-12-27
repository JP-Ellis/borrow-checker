/**
 * Direct reads of a test's database, for asserting on what was stored, and
 * the one write the UI and CLI offer no shortcut for. Pass `app.dbPath`.
 */
import Database from 'better-sqlite3';

/** One row of `transaction_metadata`, in display order. */
export interface MetaRow {
  key: string;
  value_text: string;
  /** 1 when the value could not be read as its key's registered type. */
  mismatched: number;
}

/** A posting as stored: `amount` is null for an elided leg. */
export interface PostingRow {
  account_name: string;
  amount: string | null;
  commodity: string | null;
}

/** Runs `query` on a read-only connection to `dbPath`. */
function read<T>(dbPath: string, query: (db: Database.Database) => T): T {
  const db = new Database(dbPath, { readonly: true });
  try {
    return query(db);
  } finally {
    db.close();
  }
}

/**
 * Finds the newest transaction whose `payee` metadata holds `payee`. Keys can
 * repeat, so any matching entry counts.
 */
export function dbTransactionIdByPayee(dbPath: string, payee: string): string | undefined {
  return read(dbPath, (db) => {
    const row = db
      .prepare(
        `SELECT t.id AS id
           FROM transactions t
           JOIN transaction_metadata m ON m.transaction_id = t.id
          WHERE m.key = 'payee' AND m.value_text = ?
          ORDER BY t.date DESC
          LIMIT 1`,
      )
      .get(payee) as { id: string } | undefined;
    return row?.id;
  });
}

/** How many transactions carry `payee` as a metadata entry. */
export function dbCountByPayee(dbPath: string, payee: string): number {
  return read(dbPath, (db) => {
    const row = db
      .prepare(
        `SELECT COUNT(DISTINCT transaction_id) AS n
           FROM transaction_metadata
          WHERE key = 'payee' AND value_text = ?`,
      )
      .get(payee) as { n: number };
    return row.n;
  });
}

/** Every metadata entry on one transaction, in display order. */
export function dbTransactionMetadata(dbPath: string, txId: string): MetaRow[] {
  return read(dbPath, (db) =>
    db
      .prepare(
        `SELECT key, value_text, mismatched
           FROM transaction_metadata
          WHERE transaction_id = ?
          ORDER BY position`,
      )
      .all(txId) as MetaRow[]);
}

/** The registered type of one metadata key, if the registry holds it. */
export function dbMetadataKeyType(dbPath: string, key: string): string | undefined {
  return read(dbPath, (db) => {
    const row = db.prepare('SELECT value_type FROM metadata_keys WHERE key = ?').get(key) as
      { value_type: string } | undefined;
    return row?.value_type;
  });
}

/** The transaction's postings in display order. */
export function dbPostings(dbPath: string, txId: string): PostingRow[] {
  return read(dbPath, (db) =>
    db
      .prepare(
        `SELECT a.name AS account_name, p.amount, p.commodity
           FROM postings p
           JOIN accounts a ON a.id = p.account_id
          WHERE p.transaction_id = ?
          ORDER BY p.position`,
      )
      .all(txId) as PostingRow[]);
}

/** The id of the account named `leaf`, as used in `/accounts/<id>`. */
export function dbAccountId(dbPath: string, leaf: string): string {
  return read(dbPath, (db) => {
    const row = db.prepare('SELECT id FROM accounts WHERE name = ?').get(leaf) as { id: string } | undefined;
    if (row === undefined) throw new Error(`no account named ${leaf}`);
    return row.id;
  });
}

/**
 * Marks the account named `leaf` as closed on `closedOn`, so a posting dated
 * after it draws a write warning. The seed has no closed account.
 */
export function dbCloseAccount(dbPath: string, leaf: string, closedOn: string): void {
  const db = new Database(dbPath);
  try {
    const { changes } = db.prepare('UPDATE accounts SET closed_on = ? WHERE name = ?').run(closedOn, leaf);
    if (changes !== 1) throw new Error(`expected one account named ${leaf}, updated ${changes}`);
  } finally {
    db.close();
  }
}
