/** Links between the import page and Settings. */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { expect, test } from './support/app.js';
import { previewBody, row, serveBatches, serveProfiles } from './support/import.js';
import { reply } from './support/rpc.js';

test('an unregistered commodity links to Settings → Currencies', async ({ page }) => {
  await serveProfiles(page);
  await serveBatches(page, () => []);
  await page.route('**/rpc/preview_import', (route) => route.fulfill({ json: reply({ kind: 'ready', ...previewBody(
    [row(1, { kind: 'skipped', cause: 'unregistered commodity' })],
    { skipped_postings: 1, unresolved_commodities: [{ name: 'XYZ', postings: 1 }],
      skips_by_cause: [{ cause: 'unregistered commodity', postings: 1 }] },
  ) }) }));
  await page.goto('/import?profile=mock-bank');
  await page.getByTestId('import-blockers').getByRole('link', { name: /Currencies/ }).click();
  await expect(page).toHaveURL(/\/settings\?section=currencies$/);
  await expect(page.getByTestId('settings-nav-currencies')).toHaveAttribute('aria-current', 'page');
});

test('a link to a missing snapshot says retention or a delete removed it', async ({ page }) => {
  await page.route('**/rpc/list_backups', (route) => route.fulfill({ json: reply([{
    file_name: '20261010-020000000.pre-discard.sqlite',
    path: '/backups/ledger_x/20261010-020000000.pre-discard.sqlite',
    kind: 'pre-discard', created_at: '2026-10-10T02:00:00', size_bytes: 1024,
  }]) }));
  await page.goto('/settings?section=backup&backup=%2Fbackups%2Fledger_x%2F20261001-020000000.pre-discard.sqlite');
  await expect(page.getByTestId('backup-missing')).toHaveText(
    'That snapshot is no longer in the backup pool; retention or a delete removed it.',
  );
  await expect(page.getByTestId('backup-list').locator('li[data-highlighted="true"]')).toHaveCount(0);
});

test.describe('against the real server and csv plugin', () => {
  test.use({ plugins: true });
  // The server and each CLI call that uses a plugin compile them again.
  test.describe.configure({ timeout: 120_000 });

  test('a discard links to its snapshot in Settings → Backup', async ({ app, page }) => {
    const account = 'Assets:Import Test:Everyday';
    mkdirSync(join(app.docs, 'import-test'));
    writeFileSync(
      join(app.docs, 'import-test', 'statement.csv'),
      'Date,Amount,Description\n2026-01-12,-18.00,Opal top-up\n',
    );
    const config = join(app.docs, 'e2e-csv.toml');
    writeFileSync(
      config,
      [
        `account = "${account}"`,
        'commodity = "AUD"',
        'source_dir = "import-test"',
        'source_glob = "*.csv"',
        'date_column = "Date"',
        'date_format = "%Y-%m-%d"',
        'description_column = "Description"',
        '',
        '[amount_columns]',
        'style = "single"',
        'column = "Amount"',
        '',
      ].join('\n'),
    );
    app.cli('account', 'create', account, '--opened-on', '2026-01-01');
    app.cli('profile', 'create', '--name', 'e2e-csv', '--importer', 'csv', '--config', config);
    app.cli('import', 'run', '--profile', 'e2e-csv');

    await page.goto('/import');
    const batch = page.locator('[data-testid^="import-batch-row-"]').filter({ hasText: 'e2e-csv' });
    await batch.getByTestId('discard-arm').click();
    await batch.getByTestId('discard-confirm').click();
    await batch.getByTestId('restore-snapshot-link').click();
    await expect(page).toHaveURL(/\/settings\?section=backup&backup=/);
    await expect(page.getByTestId('backup-list').locator('li[data-highlighted="true"]')).toContainText(
      'pre-discard',
    );
  });
});
