import '../../app.scss';
import { expect, test, vi } from 'vitest';
import { page } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type { ReportTable as Table } from '#lib/api/generated/contract.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { COMMODITIES } from '#lib/testing/editing.ts';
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
    provide: () => provideCurrencies({ list: COMMODITIES, refresh: () => {} }),
    component: ReportTable,
    with: { table, ontarget },
  });
  return { screen, ontarget };
}

test('a toned row carries a mark that does not depend on colour', async () => {
  const { screen } = await show(split());
  const mark = (owner: string) =>
    screen
      .getByRole('rowheader', { name: new RegExp(`^${owner}`) })
      .getByRole('img', { name: 'needs attention' });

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

  expect(headers.map((header) => header.textContent?.replaceAll(/\s+/g, ' ').trim())).toEqual([
    'Alex',
    'Sam !',
    'Joint !',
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

test('a statement of four-digit amounts fits a phone', async () => {
  await page.viewport(375, 800);
  const { screen } = await show(
    split({
      rows: [
        {
          cells: [
            textCell('Conflict'),
            { number: amount('12').value },
            amountCell('1318.00'),
            amountCell('1278.00'),
            amountCell('-40.00'),
          ],
          tone: 'bad',
          target: 'Conflict',
        },
      ],
    }),
  );
  // The page leaves 18px on each side.
  screen.container.style.width = '339px';
  const room = screen.container.getBoundingClientRect().right;
  for (const cell of screen.container.querySelectorAll('tr > :last-child')) {
    expect(cell.getBoundingClientRect().right).toBeLessThanOrEqual(room);
  }
  await expect.element(screen.getByText(/A\$40\.00/)).toBeInViewport({ ratio: 1 });
});

test('a table shows on which side more of it lies', async () => {
  const { screen } = await show(split({ title: 'Owners' }));
  const region = screen.getByRole('region', { name: 'Owners' });
  const sides = () =>
    ['more_before', 'more_after'].filter((side) =>
      screen.container.querySelector('.frame')?.classList.contains(side),
    );
  screen.container.style.width = '200px';
  await expect.poll(sides).toEqual(['more_after']);
  region.element().scrollLeft = 20;
  await expect.poll(sides).toEqual(['more_before', 'more_after']);
  region.element().scrollLeft = 2000;
  await expect.poll(sides).toEqual(['more_before']);
  screen.container.style.width = '1200px';
  await expect.poll(sides).toEqual([]);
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

  expect(screen.container.querySelector('tfoot')?.textContent).toMatch(/Total.*!.*475\.00/s);
});
