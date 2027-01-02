import { expect, test, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { ReportTable as Table } from '#lib/api/generated/contract.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import { amountCell, statementDocument, textCell } from '#lib/testing/reports.ts';
import ReportTable from './ReportTable.svelte';

/** The table of the example statement, with `fields` over it. */
function split(fields: Partial<Table> = {}): Table {
  for (const block of statementDocument().sections.flatMap(({ blocks }) => blocks)) {
    if ('table' in block) return { ...block.table, ...fields };
  }
  throw new Error('the statement has no table');
}

async function show(table: Table) {
  const ontarget = vi.fn<(key: string) => void>();
  const screen = await render(Harness, {
    provide: () => provideCurrencies({ list: [], refresh: () => {} }),
    component: ReportTable,
    with: { table, ontarget },
  });
  return { screen, ontarget };
}

test('a toned row carries a mark that does not depend on colour', async () => {
  const { screen } = await show(split());
  const mark = (owner: string) =>
    screen
      .getByRole('row', { name: new RegExp(`^${owner} `) })
      .getByRole('cell', { name: 'needs attention' });

  await expect.element(mark('Sam')).toHaveTextContent('!');
  await expect.element(mark('Alex')).not.toBeInTheDocument();
});

test('a row with a target calls ontarget with its key', async () => {
  const { screen, ontarget } = await show(
    split({ rows: [{ cells: [textCell('Payment')], tone: 'bad', target: 'report:Payment' }] }),
  );

  await screen.getByRole('button', { name: 'Payment', exact: true }).click();
  expect(ontarget).toHaveBeenCalledExactlyOnceWith('report:Payment');
});

test('a row without a label still names its button', async () => {
  const { screen } = await show(
    split({ rows: [{ cells: ['empty'], tone: 'neutral', target: 'report:Payment' }] }),
  );

  await expect.element(screen.getByRole('button', { name: '—', exact: true })).toBeVisible();
});

test('each row is headed by its first cell', async () => {
  const { screen } = await show(split());
  const headers = screen.getByRole('rowheader').elements();

  expect(headers.map((header) => header.textContent?.trim())).toEqual([
    'Alex',
    'Sam',
    'Joint',
    'Total',
  ]);
});

test('a table takes the focus only while it is wider than its page', async () => {
  const { screen } = await show(split({ title: 'Owners' }));
  const region = screen.getByRole('region', { name: 'Owners' });
  screen.container.style.width = '200px';
  await expect.element(region).toHaveAttribute('tabindex', '0');

  screen.container.style.width = '1200px';
  await expect.element(region).not.toBeInTheDocument();
});

test('markup in a cell is shown as text', async () => {
  const markup = '<img src=x>';
  const { screen } = await show(
    split({ rows: [{ cells: [textCell(markup)], tone: 'neutral', target: null }] }),
  );

  await expect.element(screen.getByText(markup)).toBeVisible();
  expect(screen.container.querySelector('img')).toBeNull();
});

test('the footer renders in a tfoot', async () => {
  const { screen } = await show(
    split({
      footer: { cells: [textCell('Total'), amountCell('475.00')], tone: 'bad', target: null },
    }),
  );

  expect(screen.container.querySelector('tfoot')?.textContent).toMatch(/Total.*475\.00.*!/s);
});
