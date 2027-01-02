import { afterEach, expect, test, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { ReportDefinitionInfo } from '#lib/api/generated/contract.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import Harness from '#lib/testing/Harness.svelte';
import { page } from '#lib/testing/navigation.svelte.ts';
import { definition } from '#lib/testing/reports.ts';
import type { WriteEpoch } from '#lib/write-epoch.svelte.ts';
import Page from './+page.svelte';

vi.mock('$app/state', () => import('#lib/testing/navigation.svelte.ts'));
afterEach(() => vi.unstubAllGlobals());

const failure = (detail: string) => Response.json({ kind: 'internal', detail }, { status: 500 });

const described = (title: string) =>
  Response.json({ value: { title, description: 'Who owes what', params: [] }, warnings: [] });

/** The list of `definitions`. `describe` answers for each report. */
async function listPage(
  definitions: ReportDefinitionInfo[] | Response,
  describe = async (name: string): Promise<Response> =>
    name === 'split' ? described('Card split') : failure('the config names no card'),
) {
  page.url = new URL('http://test/reports?q=wax&p.statement=2026-11');
  const asked: string[] = [];
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    if (url.endsWith('list_report_definitions')) {
      return definitions instanceof Response
        ? definitions.clone()
        : Response.json({ value: definitions, warnings: [] });
    }
    const { name } = JSON.parse(init.body as string);
    asked.push(name);
    return describe(name);
  });
  let writes!: WriteEpoch;
  const screen = await render(Harness, {
    provide: () => {
      ({ writes } = provideEditing());
    },
    component: Page,
    with: { params: {}, data: {} },
  });
  return { screen, asked, writes };
}

test('each installed definition is a link to its report', async () => {
  const { screen } = await listPage([definition('broken'), definition('split')]);
  const split = screen.getByRole('link', { name: /Card split.*split.*Who owes what/ });
  // The filter stays, and the parameters of the report shown before do not.
  await expect.element(split).toHaveAttribute('href', '/reports/split?q=wax');

  const broken = screen.getByRole('link', { name: /broken.*the config names no card/ });
  await expect.element(broken).toHaveAttribute('href', '/reports/broken?q=wax');
});

test('a slow report does not hold back the title of a quick one', async () => {
  const slow = Promise.withResolvers<Response>();
  const { screen } = await listPage([definition('slow'), definition('split')], async (name) =>
    name === 'slow' ? slow.promise : described('Card split'),
  );
  await expect.element(screen.getByRole('heading', { name: 'Card split' })).toBeVisible();
  await expect.element(screen.getByRole('heading', { name: 'slow' })).toBeVisible();
  slow.resolve(described('Every year'));
  await expect.element(screen.getByRole('heading', { name: 'Every year' })).toBeVisible();
});

test('a late description does not replace a newer one', async () => {
  const old = Promise.withResolvers<Response>();
  let reply = old.promise;
  const { screen, asked, writes } = await listPage([definition('split')], () => reply);
  await expect.poll(() => asked).toEqual(['split']);
  reply = Promise.resolve(described('New title'));
  writes.bump();
  await expect.element(screen.getByRole('heading', { name: 'New title' })).toBeVisible();
  old.resolve(described('Old title'));
  await old.promise;
  await new Promise((resolve) => setTimeout(resolve));
  await expect.element(screen.getByRole('heading', { name: 'New title' })).toBeVisible();
});

test('a definition whose reporter is missing is not a link and says why', async () => {
  const { screen, asked } = await listPage([definition('split', { installed: false })]);
  await expect.element(screen.getByText('reporter statement-split is not installed')).toBeVisible();
  await expect.element(screen.getByRole('link')).not.toBeInTheDocument();
  expect(asked).toEqual([]);
});

test('an empty ledger names the command that creates a report', async () => {
  const { screen } = await listPage([]);
  await expect.element(screen.getByText('borrow-checker report definition create')).toBeVisible();
});

test('a failed load shows the error', async () => {
  const { screen } = await listPage(failure('database is locked'));
  await expect.element(screen.getByRole('alert')).toMatchTextContent('database is locked');
});
