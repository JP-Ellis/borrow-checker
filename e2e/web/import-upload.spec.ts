/**
 * Statement upload against the real server and csv plugin. Svelte only:
 * `bc-ui` has no Upload control.
 */
import { closeSync, ftruncateSync, mkdirSync, openSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { expect, test } from './support/app.js';

const PROFILE = 'e2e-upload';
const ACCOUNT = 'Assets:Upload Test:Everyday';
const SOURCE = 'upload-test';

test.use({ plugins: true });
// Every CLI call compiles the plugins again.
test.describe.configure({ timeout: 120_000 });

test.beforeEach(({ app }) => {
  mkdirSync(join(app.docs, SOURCE));
  const config = join(app.docs, 'e2e-upload.toml');
  writeFileSync(
    config,
    [
      `account = "${ACCOUNT}"`,
      'commodity = "AUD"',
      `source_dir = "${SOURCE}"`,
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
  app.cli('account', 'create', ACCOUNT, '--opened-on', '2026-01-01');
  app.cli('profile', 'create', '--name', PROFILE, '--importer', 'csv', '--config', config);
});

const file = (name: string, ...rows: string[]) => ({
  name,
  mimeType: 'text/csv',
  buffer: Buffer.from(['Date,Amount,Description', ...rows, ''].join('\n')),
});

test('the statements the server takes preview and import, and the refused ones say why', async ({ app, page }) => {
  const january = file('january.csv', '2026-01-05,-42.50,Woolworths Metro');
  writeFileSync(join(app.docs, SOURCE, january.name), january.buffer);
  await page.goto('/import');

  const input = page.getByLabel(`Upload statements for ${PROFILE}`);
  await input.setInputFiles([
    file('january.csv', '2026-01-06,-9.99,Corner Newsagent'),
    file('february.csv', '2026-02-12,-18.00,Opal top-up'),
    file('notes.txt'),
  ]);

  const uploads = page.getByTestId('import-uploads');
  await expect(uploads.getByRole('status')).toHaveText('Upload finished: 1 stored · 2 not stored');
  await expect(uploads.getByRole('listitem')).toContainText([
    "a different file named 'january.csv' is already there",
    'february.csv',
    "it reads only names that match '*.csv'",
  ]);
  // A chooser raises no event for a file the input still holds.
  await expect(input).toHaveValue('');

  await page.getByRole('button', { name: 'Commit: 2 new' }).click();
  await expect(page.getByTestId('import-outcome')).toContainText('2 new');
  const listed = JSON.parse(app.cli('transaction', 'list', '--json')) as
    { value: { transaction: { description: string } }[] };
  const descriptions = listed.value.map(({ transaction }) => transaction.description);
  expect(descriptions).toEqual(expect.arrayContaining(['Woolworths Metro', 'Opal top-up']));
  expect(descriptions).not.toContain('Corner Newsagent');
});

test('a file over the limit is refused by its size, and nothing previews', async ({ app, page }, testInfo) => {
  const path = testInfo.outputPath('large.csv');
  const handle = openSync(path, 'w');
  ftruncateSync(handle, 64 * 1024 * 1024 + 1);
  closeSync(handle);
  await page.goto('/import');

  await page.getByLabel(`Upload statements for ${PROFILE}`).setInputFiles(path);

  const uploads = page.getByTestId('import-uploads');
  await expect(uploads.getByRole('listitem')).toContainText('the file is over 64 MiB');
  await expect(uploads.getByRole('status')).toHaveText('Upload finished: 1 not stored');
  await expect(page.getByTestId('import-preview')).toHaveCount(0);
  expect(readdirSync(join(app.docs, SOURCE))).toEqual([]);
});
