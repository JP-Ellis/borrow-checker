/** The report pages over the `statement-split` plugin and a card of its own. */
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { expect, test } from './support/app.js';

test.use({ plugins: true });
// The server and each CLI call that uses a plugin compile them again.
test.describe.configure({ timeout: 120_000 });

const LEDGER = `
2020-01-01 open Liabilities:SplitCard AUD
2020-01-01 open Assets:Offset AUD
2020-01-01 open Assets:Offset:Alex AUD
2020-01-01 open Assets:Offset:Joint AUD
2020-01-01 open Expenses:Outings AUD

2026-05-02 * "Haircut" #alex
  processed: 2026-05-03
  Liabilities:SplitCard  -30.00 AUD
  Expenses:Outings        30.00 AUD

2026-05-04 * "Groceries"
  processed: 2026-05-05
  Liabilities:SplitCard  -60.00 AUD
  Expenses:Outings        60.00 AUD
`;

const SPLIT = {
  account: 'Liabilities:SplitCard',
  close_day: 15,
  funding: 'Assets:Offset',
  owners: [
    { label: 'Alex', tag: 'alex', envelope: 'Assets:Offset:Alex' },
    { label: 'Joint', envelope: 'Assets:Offset:Joint' },
  ],
};

test('a reader goes from the list to an owner’s purchase, whose tag moves it to another', async ({ app, page }) => {
  const write = (name: string, text: string) => {
    const path = join(app.docs, name);
    writeFileSync(path, text);
    return path;
  };
  write('card.beancount', LEDGER);
  const profile = write('profile.json', JSON.stringify({ source_file: 'card.beancount' }));
  app.cli('profile', 'create', '--name', 'card', '--importer', 'beancount', '--config', profile);
  app.cli('import', 'run', '--profile', 'card');
  const config = write('split.json', JSON.stringify(SPLIT));
  app.cli('report', 'definition', 'create', '--name', 'split', '--reporter', 'statement-split', '--config', config);

  await page.goto('/reports');
  await page.getByRole('link', { name: /Card split/ }).click();
  await page.getByLabel('Statement', { exact: true }).selectOption('2026-05');
  await expect(page).toHaveURL(/\/reports\/split\?p\.statement=2026-05$/);

  const owner = (name: string) => page.getByRole('row').filter({ hasText: name });
  const group = (name: string) => page.getByRole('button', { name: new RegExp(`^${name} \\(`) });
  await expect(owner('Joint')).toContainText('A$60.00');
  await owner('Alex').getByRole('button').click();
  await expect(group('Alex')).toBeFocused();
  await expect(group('Alex')).toBeInViewport();

  await page.getByText('Haircut').click();
  await page.getByRole('button', { name: 'remove alex' }).click();
  await page.getByRole('button', { name: 'save transaction' }).click();

  await expect(group('Joint')).toContainText('(2)');
  await expect(owner('Joint')).toContainText('A$90.00');
  await expect(group('Alex')).toContainText('(0)');

  await page.goBack();
  await expect(page).toHaveURL(/\/reports\/split$/);
  await expect(page.getByLabel('Statement', { exact: true })).not.toHaveValue('2026-05');
});
