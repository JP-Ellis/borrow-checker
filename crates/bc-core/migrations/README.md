# Migrations

A merged migration never changes, comments included, because sqlx compares
checksums against those stored in each database. Every schema change is a new
file named `{yyyymmddHHMM}_{description}.sql`.

Each new migration ships with a test that applies the earlier migrations,
inserts representative rows, applies the new one and asserts that the rows
survive.

JSON columns follow the same rule, because stored rows outlive the code that
wrote them. A new field needs `#[serde(default)]` or a migration that rewrites
the old rows.

All pending migrations run in one transaction, so that a failed upgrade changes
nothing. A migration therefore cannot use `-- no-transaction`, `BEGIN` or
`COMMIT`, and `PRAGMA foreign_keys` has no effect inside it.

To rebuild a table that others reference, set `PRAGMA defer_foreign_keys = ON`,
copy its rows to a temporary table, then drop it and recreate it under the same
name. The drop also removes the table's indexes and triggers, so recreate them.
It still fires `ON DELETE CASCADE` and `SET NULL`, so save and restore the child
rows those would change
([#874](https://github.com/JP-Ellis/borrow-checker/issues/874) tracks a guard).

The fixtures in `../src/fixtures/` pin those stored formats. A new stored field
or enum value gets a new fixture line in the same PR:

- `events-v1.jsonl` is append-only. Append a line that holds the new field or
  value.
  The tests read each line as it stands once a ledger holding it opens, after
  `../src/cost_currency.rs` has named the currency of a bare acquisition cost.
- A `transaction-v{n}.json` file never changes. Add the next one and list it in
  `TRANSACTIONS` in `../src/events.rs`.

The header comment of `0001_initial_schema.sql` explains why some `NOT NULL`
columns have no `DEFAULT`.
