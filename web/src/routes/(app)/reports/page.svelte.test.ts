import { afterEach, expect, test, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { ReportDefinitionInfo } from '#lib/api/generated/contract.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import Harness from '#lib/testing/Harness.svelte';
import { page } from '#lib/testing/navigation.svelte.ts';
import { definition } from '#lib/testing/reports.ts';
import Page from './+page.svelte';

vi.mock('$app/state', () => import('#lib/testing/navigation.svelte.ts'));
afterEach(() => vi.unstubAllGlobals());

const failure = (detail: string) => Response.json({ kind: 'internal', detail }, { status: 500 });

/** The list of `definitions`, in which only `split` can describe itself. */
async function listPage(definitions: ReportDefinitionInfo[] | Response) {
  page.url = new URL('http://test/reports?q=wax&p.statement=2026-11');
  const described: string[] = [];
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    if (url.endsWith('list_report_definitions')) {
      return definitions instanceof Response
        ? definitions.clone()
        : Response.json({ value: definitions, warnings: [] });
    }
    const { name } = JSON.parse(init.body as string);
    described.push(name);
    if (name !== 'split') return failure('the config names no card');
    const value = { title: 'Card split', description: 'Who owes what', params: [] };
    return Response.json({ value, warnings: [] });
  });
  const screen = await render(Harness, {
    provide: () => void provideEditing(),
    component: Page,
    with: { params: {}, data: {} },
  });
  return { screen, described };
}

test('each installed definition is a link to its report', async () => {
  const { screen } = await listPage([definition('broken'), definition('split')]);
  const split = screen.getByRole('link', { name: /Card split.*split.*Who owes what/ });
  // The filter stays, and the parameters of the report shown before do not.
  await expect.element(split).toHaveAttribute('href', '/reports/split?q=wax');

  const broken = screen.getByRole('link', { name: /broken.*the config names no card/ });
  await expect.element(broken).toHaveAttribute('href', '/reports/broken?q=wax');
});

test('a definition whose reporter is missing is not a link and says why', async () => {
  const { screen, described } = await listPage([definition('split', { installed: false })]);
  await expect.element(screen.getByText('reporter statement-split is not installed')).toBeVisible();
  await expect.element(screen.getByRole('link')).not.toBeInTheDocument();
  expect(described).toEqual([]);
});

test('an empty ledger names the command that creates a report', async () => {
  const { screen } = await listPage([]);
  await expect.element(screen.getByText('borrow-checker report definition create')).toBeVisible();
});

test('a failed load shows the error', async () => {
  const { screen } = await listPage(failure('database is locked'));
  await expect.element(screen.getByRole('alert')).toMatchTextContent('database is locked');
});
