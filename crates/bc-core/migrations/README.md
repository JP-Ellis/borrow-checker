# Migrations

A merged migration never changes, comments included, because sqlx compares
checksums against those stored in each database. Every schema change is a new
file named `{yyyymmddHHMM}_{description}.sql`.

Each new migration ships with a test that applies the earlier migrations,
inserts representative rows, applies the new one and asserts that the rows
survive.

JSON columns follow the same rule, because stored rows outlive the code that
wrote them. A new field needs `#[serde(default)]` or a migration that rewrites
the old rows. The `-v1` fixtures in `../src/fixtures/` are append-only.

The header comment of `0001_initial_schema.sql` explains why some `NOT NULL`
columns have no `DEFAULT`.
