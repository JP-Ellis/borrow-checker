import '../../../../app.scss';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { page as browser, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type {
  ReportDocument,
  ReportInfo,
  ReportParam,
  ReportSection,
  TagInfo,
} from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import type { ToastStore } from '#lib/stores/toasts.svelte.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import Harness from '#lib/testing/Harness.svelte';
import { navigation, page } from '#lib/testing/navigation.svelte.ts';
import { statementDocument, statementInfo } from '#lib/testing/reports.ts';
import { SaveServer } from '#lib/testing/saves.ts';
import type { WriteEpoch } from '#lib/write-epoch.svelte.ts';
import Page from './+page.svelte';

vi.mock('$app/state', () => import('#lib/testing/navigation.svelte.ts'));
vi.mock('$app/navigation', () => import('#lib/testing/navigation.svelte.ts'));

beforeEach(async () => {
  await browser.viewport(1280, 800);
});
afterEach(() => {
  vi.unstubAllGlobals();
  navigation.hold = undefined;
});

type Run = (params: ReportParam[]) => ReportDocument | Response | Promise<ReportDocument>;

const refusal = (kind: string, detail: string) =>
  Response.json({ kind, detail }, { status: kind === 'validation' ? 422 : 500 });

interface Server {
  run: Run;
  info: ReportInfo | Response | Promise<ReportInfo>;
  tags: TagInfo[] | Response;
}

/** The report `split` at `search`. `server` answers, and a test can change it. */
async function reportPage(search = '', replies: Partial<Server> = {}) {
  page.url = new URL(`http://test/reports/split${search}`);
  const server: Server = {
    run: () => statementDocument(),
    info: statementInfo(),
    tags: [],
    ...replies,
  };
  const ran: ReportParam[][] = [];
  const document = statementDocument();
  const saves = new SaveServer(
    document.sections
      .flatMap(({ blocks }) => blocks)
      .flatMap((block) => ('transactions' in block ? block.transactions.groups : []))
      .flatMap(({ items }) => items.map(({ transaction }) => transaction)),
  );
  const answer = (value: unknown) =>
    value instanceof Response ? value.clone() : Response.json({ value, warnings: [] });
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    if (url.endsWith('describe_report')) return answer(await server.info);
    if (url.endsWith('list_tags')) return answer(server.tags);
    if (!url.endsWith('run_report')) return saves.fetch(url, init);
    const { params } = JSON.parse(init.body as string);
    ran.push(params);
    return answer(await server.run(params));
  });
  const props = $state({ params: { name: 'split' }, data: {} });
  let writes!: WriteEpoch;
  let toasts!: ToastStore;
  const screen = await render(Harness, {
    provide: () => {
      ({ writes, toasts } = provideEditing());
      provideFilter(new FilterStore(() => page.url, vi.fn(), FALLBACK_PERIOD_DEFAULTS));
    },
    component: Page,
    with: props,
  });
  return {
    screen,
    server,
    saves,
    props,
    ran,
    writes,
    toasts,
    title: screen.getByRole('heading', { level: 1 }),
    statement: screen.getByLabelText('Statement', { exact: true }),
    button: (name: RegExp | string) => screen.getByRole('button', { name }),
    /** What dims with the figures: the nearest part that says whether it is busy. */
    body: () => screen.container.querySelector('table')?.closest('[aria-busy]'),
    /** What a screen reader hears of the document. */
    status: screen.container.querySelector('[role="status"].sr-only'),
    row: (id: string) => screen.container.querySelector<HTMLElement>(`[data-tx-id="${id}"]`),
  };
}

const DECEMBER = 'Card split: statement 16 Nov to 15 Dec';
const titled = (title: string): ReportDocument => ({ ...statementDocument(), title });
const chosen = (choice: string) => [{ key: 'statement', value: { choice } }];

// MARK: The document

test('the report renders its title, stats, table and groups', async () => {
  const { screen, title, button } = await reportPage();
  await expect.element(title).toHaveTextContent(DECEMBER);
  await expect.element(screen.getByText('Paid 29 Dec')).toBeVisible();
  await expect.element(screen.getByText('Expected').first()).toBeVisible();
  await expect.element(screen.getByRole('table').first()).toBeVisible();
  await expect.element(button(/^Joint \(3\)/)).toBeVisible();
  expect(document.title).toBe(`${DECEMBER} · borrow-checker`);
});

test('warnings are listed above the sections', async () => {
  const { screen } = await reportPage();
  const warning = screen.getByRole('list', { name: 'report warnings' }).getByRole('listitem');
  await expect.element(warning).toMatchTextContent('! no usable processed date');
  const first = screen.getByText('Recorded').first().element();
  expect(warning.element().compareDocumentPosition(first)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
});

test("clicking an owner opens and reveals that owner's purchases", async () => {
  const { screen, button } = await reportPage();
  await button('Alex').click();
  await expect.element(screen.getByText('Haircut')).toBeVisible();
  await expect.element(button(/^Alex \(2\)/)).toHaveFocus();
  await expect.element(button(/^Alex \(2\)/)).toBeInViewport();
});

test('a target in a folded section, without transactions, takes the focus', async () => {
  const report = statementDocument();
  const purchases = report.sections[1] as ReportSection;
  purchases.collapsed = true;
  const [block] = purchases.blocks;
  if (block && 'transactions' in block) {
    for (const group of block.transactions.groups) group.items = [];
  }
  const { button } = await reportPage('', { run: () => report });
  await expect.element(button('Sam')).toBeVisible();
  await expect.element(button(/^Sam \(0\)/)).not.toBeInTheDocument();

  await button('Sam').click();
  await expect.element(button(/^Sam \(0\)/)).toHaveFocus();
});

// MARK: Parameters

test('the address supplies the parameters sent to run_report', async () => {
  const { statement, ran } = await reportPage('?p.statement=2026-11');
  await expect.element(statement).toHaveValue('2026-11');
  expect(ran).toEqual([chosen('2026-11')]);
});

test('choosing a statement updates the address and re-runs', async () => {
  const { statement, ran } = await reportPage('?q=wax');
  await statement.selectOptions('2026-11');
  await expect.poll(() => page.url.search).toBe('?q=wax&p.statement=2026-11');
  await expect.poll(() => ran).toEqual([[], chosen('2026-11')]);
});

test('two quick changes to different parameters both survive', async () => {
  const note = {
    key: 'note',
    label: 'Note',
    required: false,
    kind: 'text',
    default: null,
  } as const;
  const info = statementInfo();
  const { screen, statement, ran } = await reportPage('', {
    info: { ...info, params: [note, ...info.params] },
  });
  const { promise, resolve } = Promise.withResolvers<void>();
  navigation.hold = promise;

  await statement.selectOptions('2026-11');
  await screen.getByLabelText('Note').fill('wax');
  await userEvent.keyboard('{Enter}');
  resolve();

  await expect.poll(() => page.url.search).toBe('?p.statement=2026-11&p.note=wax');
  const both = [{ key: 'note', value: { text: 'wax' } }, ...chosen('2026-11')];
  await expect.poll(() => ran).toEqual([[], chosen('2026-11'), both]);
});

test('a value in the address that cannot be read is named', async () => {
  const { screen, ran } = await reportPage('?p.colour=red');
  await expect.element(screen.getByText(/gives “colour” a value .* did not use/)).toBeVisible();
  expect(ran).toEqual([[]]);
});

test('a failed load of the tags is shown', async () => {
  const { screen, server, writes } = await reportPage('', {
    tags: refusal('internal', 'database is locked'),
  });
  await expect
    .element(screen.getByRole('alert'))
    .toMatchTextContent("Couldn't load the tags: internal error: database is locked");
  server.tags = [];
  writes.bump();
  await expect.element(screen.getByRole('alert')).not.toBeInTheDocument();
});

test('a failed reload of the parameters says that the form is from before it', async () => {
  const { server, screen, statement, writes } = await reportPage();
  await expect.element(statement).toBeVisible();
  server.info = refusal('internal', 'database is locked');
  writes.bump();
  await expect
    .element(screen.getByRole('alert'))
    .toMatchTextContent(/database is locked\. The form shows the parameters from before it/);
  await expect.element(statement).toBeVisible();
});

// MARK: Runs

test('a late reply for old parameters is not shown as current', async () => {
  const { server, title, statement, body, status } = await reportPage();
  await expect.element(title).toHaveTextContent(DECEMBER);
  await expect.poll(() => status?.textContent).toBe(DECEMBER);
  await expect.poll(() => body()?.getAttribute('aria-busy')).toBe('false');
  expect(body()).not.toHaveClass('busy');
  const old = Promise.withResolvers<ReportDocument>();
  const fresh = Promise.withResolvers<ReportDocument>();
  server.run = ([param]) =>
    param && 'choice' in param.value && param.value.choice === '2026-11'
      ? old.promise
      : fresh.promise;

  await statement.selectOptions('2026-11');
  await statement.selectOptions('overview');
  old.resolve(titled('November'));
  // The old document stays on show, marked busy.
  await expect.element(title).toHaveTextContent(DECEMBER);
  expect(title.element().closest('[aria-busy]')).toHaveAttribute('aria-busy', 'true');
  expect(body()).toHaveAttribute('aria-busy', 'true');
  expect(body()).toHaveClass('busy');
  expect(status).toHaveTextContent(DECEMBER);
  expect(document.title).toBe('Card split · borrow-checker');

  fresh.resolve(titled('Every statement'));
  await expect.element(title).toHaveTextContent('Every statement');
  expect(title.element().closest('[aria-busy]')).toHaveAttribute('aria-busy', 'false');
  expect(body()).not.toHaveClass('busy');
  await expect.poll(() => status?.textContent).toBe('Every statement');
});

test('the report stays dimmed until its parameters have loaded again', async () => {
  const { server, title, writes, body } = await reportPage();
  await expect.element(title).toHaveTextContent(DECEMBER);
  const info = Promise.withResolvers<ReportInfo>();
  server.info = info.promise;
  server.run = () => titled('After the write');
  writes.bump();
  await expect.element(title).toHaveTextContent('After the write');
  expect(body()).toHaveClass('busy');
  info.resolve(statementInfo());
  await expect.poll(() => body()?.getAttribute('aria-busy')).toBe('false');
});

test('the report runs again when the window regains the focus', async () => {
  const { server, title, statement, ran } = await reportPage();
  await expect.element(title).toHaveTextContent(DECEMBER);
  server.run = () => titled('From another window');
  const info = statementInfo();
  server.info = { ...info, params: info.params.map((spec) => ({ ...spec, label: 'Period' })) };
  window.dispatchEvent(new Event('focus'));
  await expect.element(title).toHaveTextContent('From another window');
  await expect.element(statement).not.toBeInTheDocument();
  expect(ran).toEqual([[], []]);
});

test('a refused parameter shows the error and a reset link, without the old report', async () => {
  const { server, screen, statement, button } = await reportPage();
  await expect.element(button(/^Alex \(2\)/)).toBeVisible();
  server.run = () => refusal('validation', 'not a statement of the card');
  await statement.selectOptions('2026-11');

  await expect.element(screen.getByRole('alert')).toMatchTextContent('not a statement of the card');
  const reset = screen.getByRole('link', { name: 'Reset parameters' });
  await expect.element(reset).toHaveAttribute('href', '/reports/split');
  await expect.element(button(/^Alex \(2\)/)).not.toBeInTheDocument();
});

test('a retry of refused parameters keeps the error, the link and the old report hidden', async () => {
  const { server, screen, statement, button, body, ran, writes } = await reportPage();
  await expect.element(button(/^Alex \(2\)/)).toBeVisible();
  server.run = () => refusal('validation', 'not a statement of the card');
  await statement.selectOptions('2026-11');
  const alert = screen.getByRole('alert');
  await expect.element(alert).toBeVisible();

  const retry = Promise.withResolvers<ReportDocument>();
  server.run = () => retry.promise;
  writes.bump();
  await expect.poll(() => ran.length).toBe(3);
  await expect.element(alert).toMatchTextContent('not a statement of the card');
  await expect.element(screen.getByRole('link', { name: 'Reset parameters' })).toBeVisible();
  expect(body()).not.toBeVisible();

  retry.resolve(titled('November'));
  await expect.element(alert).not.toBeInTheDocument();
  await expect.element(button(/^Alex \(2\)/)).toBeVisible();
});

test('a return from a refused run is announced, and a re-run with the same title is not', async () => {
  const { server, statement, button, status, ran, writes, body } = await reportPage();
  await expect.poll(() => status?.textContent).toBe(DECEMBER);
  const heard: (string | null)[] = [];
  const observer = new MutationObserver(() => heard.push(status?.textContent ?? null));
  observer.observe(status as Element, { childList: true, characterData: true, subtree: true });

  writes.bump();
  await expect.poll(() => ran.length).toBe(2);
  await expect.poll(() => body()?.getAttribute('aria-busy')).toBe('false');
  server.run = () => refusal('validation', 'not a statement of the card');
  await statement.selectOptions('2026-11');
  await expect.element(browser.getByRole('alert')).toBeVisible();
  server.run = () => statementDocument();
  await button('use default for Statement').click();
  await expect.element(button(/^Alex \(2\)/)).toBeVisible();

  await expect.poll(() => heard).toEqual(['', DECEMBER]);
  observer.disconnect();
});

test('an unsaved draft survives a refused run', async () => {
  const { server, screen, statement, button, row } = await reportPage();
  await button('Alex').click();
  await vi.waitFor(() => expect(row('haircut')).not.toBeNull());
  await userEvent.click(row('haircut') as HTMLElement);
  await screen.getByPlaceholder('description').fill('Trim');
  server.run = () => refusal('validation', 'not a statement of the card');
  await statement.selectOptions('2026-11');
  await expect.element(screen.getByRole('alert')).toBeVisible();

  server.run = () => statementDocument();
  await button('use default for Statement').click();
  await expect.element(screen.getByPlaceholder('description')).toBeVisible();
  await expect.element(screen.getByPlaceholder('description')).toHaveValue('Trim');
});

test('a failed re-run keeps the report beneath its error', async () => {
  const { server, screen, writes, button } = await reportPage();
  await expect.element(button(/^Alex \(2\)/)).toBeVisible();
  server.run = () => refusal('internal', 'database is locked');
  writes.bump();
  await expect
    .element(screen.getByRole('alert'))
    .toMatchTextContent(/database is locked\. The report below is from before it/);
  await expect.element(button(/^Alex \(2\)/)).toBeVisible();
});

test('a report that no definition has shows the error and a link to the list', async () => {
  const { screen, server, props } = await reportPage();
  server.info = Response.json(
    { kind: 'not_found', detail: "a report definition named 'gone'" },
    { status: 404 },
  );
  props.params = { name: 'gone' };
  await expect
    .element(screen.getByRole('alert'))
    .toMatchTextContent("a report definition named 'gone'");
  await expect
    .element(screen.getByRole('link', { name: /reports/ }))
    .toHaveAttribute('href', '/reports');
  await expect.element(screen.getByRole('table')).not.toBeInTheDocument();
});

test('a saved edit re-runs the report and keeps the editor open with its warnings', async () => {
  const { screen, server, saves, ran, toasts, title, button, row } = await reportPage();
  await button('Alex').click();
  await vi.waitFor(() => expect(row('haircut')).not.toBeNull());
  await userEvent.click(row('haircut') as HTMLElement);
  saves.warnings = ['closed'];
  // The re-run adds a section and a block in front of the edited list.
  server.run = () => {
    const report = titled('After the save');
    const [, purchases] = report.sections;
    purchases?.blocks.unshift({ note: { text: 'Three owners', tone: 'neutral' } });
    report.sections.unshift({ title: 'New', collapsed: false, blocks: [] });
    return report;
  };
  await screen.getByPlaceholder('description').fill('Trim');
  await button('save transaction').click();

  await expect.element(title).toHaveTextContent('After the save');
  expect(ran).toEqual([[], []]);
  await expect.element(screen.getByTestId('tx-warnings')).toMatchTextContent('closed');
  expect(toasts.items).toEqual([]);
});

test('what the reader folded and opened stays over a change of statement', async () => {
  const { screen, server, statement, title, button } = await reportPage();
  await button('Alex').click();
  await screen.getByText('Needs attention', { exact: true }).click();
  await screen.getByText('Payment', { exact: true }).first().click();
  const payment = button(/^Payment \(1\)/);
  // A group that is alone starts open.
  await expect.element(payment).toHaveAttribute('aria-expanded', 'true');
  await payment.click();

  server.run = () => titled('November');
  await statement.selectOptions('2026-11');
  await expect.element(title).toHaveTextContent('November');
  await expect.element(button(/^Alex \(2\)/)).toHaveAttribute('aria-expanded', 'true');
  await expect.element(payment).toHaveAttribute('aria-expanded', 'false');
  await expect.element(button(/^no usable processed date/)).not.toBeInTheDocument();
});
