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

The fixtures in `../src/fixtures/` pin those stored formats. A new stored field
or enum value gets a new fixture line in the same PR:

- `events-v1.jsonl` is append-only. Append a line that holds the new field or
  value.
- A `transaction-v{n}.json` file never changes. Add the next one and list it in
  `TRANSACTIONS` in `../src/events.rs`.

The header comment of `0001_initial_schema.sql` explains why some `NOT NULL`
columns have no `DEFAULT`.
