import { tick } from 'svelte';
import { expect, test, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type {
  ReportParam,
  ReportParamKind,
  ReportParamSpec,
  ReportParamValue,
} from '#lib/api/generated/contract.ts';
import ReportParams from './ReportParams.svelte';

const ACCOUNTS = [
  { id: 'a1', name: 'Assets :: Bank' },
  { id: 'a2', name: 'Assets :: Cash' },
];
const TAGS = [
  { id: 't1', path: 'person:alex' },
  { id: 't2', path: 'person:sam' },
];
const CHOICES: ReportParamKind = {
  choice: [
    { value: '2026-12', label: 'December' },
    { value: '2026-11', label: 'November' },
  ],
};
const DECEMBER = { choice: '2026-12' };
/** 16 November to 15 December. */
const RANGE = { range: { from: '2026-11-16', until: '2026-12-16' } };

/** A parameter labelled `Box`, filed under `box`. */
function spec(kind: ReportParamKind, patch: Partial<ReportParamSpec> = {}): ReportParamSpec {
  return { key: 'box', label: 'Box', required: false, kind, default: null, ...patch };
}

/** The form of one parameter on a page that takes up every change. */
async function form(one: ReportParamSpec, given: ReportParamValue | null = null) {
  const shown = $state({
    specs: [one],
    values: (given === null ? [] : [{ key: 'box', value: given }]) as ReportParam[],
  });
  const onchange = vi.fn((values: ReportParam[]) => {
    shown.values = values;
  });
  await render(ReportParams, {
    get specs() {
      return shown.specs;
    },
    get values() {
      return shown.values;
    },
    accounts: ACCOUNTS,
    tags: TAGS,
    onchange,
  });
  return {
    onchange,
    shown,
    box: page.getByLabelText('Box', { exact: true }),
    first: page.getByLabelText('Box, first day'),
    last: page.getByLabelText('Box, last day'),
  };
}

function valued(value: ReportParamValue): ReportParam[] {
  return [{ key: 'box', value }];
}

test('choosing an option calls onchange with the new value', async () => {
  const { box, onchange } = await form(spec(CHOICES, { default: DECEMBER }));
  await expect.element(box).toHaveValue('2026-12');
  await box.selectOptions('November');
  expect(onchange.mock.calls).toEqual([[valued({ choice: '2026-11' })]]);
});

test('a change keeps the values of the other parameters', async () => {
  const onchange = vi.fn();
  const note = { key: 'note', value: { text: 'x' } };
  await render(ReportParams, {
    specs: [spec('text', { key: 'note', label: 'Note' }), spec('boolean')],
    values: [note],
    accounts: [],
    tags: [],
    onchange,
  });
  await page.getByLabelText('Box').click();
  expect(onchange.mock.calls).toEqual([[[note, ...valued({ boolean: true })]]]);
});

test('a report without parameters renders no form', async () => {
  const { container } = await render(ReportParams, {
    specs: [],
    values: [],
    accounts: [],
    tags: [],
    onchange: () => {},
  });
  expect(container.textContent).toBe('');
});

test.each<[string, ReportParamKind, string]>([
  ['text', 'text', 'Box'],
  ['date', 'date', 'Box'],
  ['range', 'range', 'Box, last day'],
  ['account', 'account', 'Box'],
  ['tag', 'tag', 'Box'],
  ['boolean', 'boolean', 'Box'],
  ['choice', CHOICES, 'Box'],
])('a required %s without a value says that it needs one', async (_, kind, name) => {
  await form(spec(kind, { required: true }));
  await expect
    .element(page.getByLabelText(name, { exact: true }))
    .toHaveAccessibleDescription('needs a value');
});

test('a text is given on Enter', async () => {
  const { box, onchange } = await form(spec('text'));
  await box.fill('wax');
  expect(onchange).not.toHaveBeenCalled();
  await userEvent.keyboard('{Enter}');
  expect(onchange.mock.calls).toEqual([[valued({ text: 'wax' })]]);
});

// MARK: Days

test('a date typed key by key is given once, on leaving its box', async () => {
  const { box, onchange } = await form(spec('date'), { date: '2026-11-16' });
  await box.click({ position: { x: 12, y: 12 } });
  // The day and the month come in the order of the locale.
  await userEvent.keyboard('10102025');
  await expect.element(box).toHaveValue('2025-10-10');
  expect(onchange).not.toHaveBeenCalled();
  await userEvent.click(document.body);
  expect(onchange.mock.calls).toEqual([[valued({ date: '2025-10-10' })]]);
});

test('a date being typed outlasts a reload of the specs', async () => {
  const { box, shown, onchange } = await form(spec('date'), { date: '2026-11-16' });
  await box.click({ position: { x: 12, y: 12 } });
  await userEvent.keyboard('10102025');
  shown.specs = [spec('date')];
  await tick();
  await expect.element(box).toHaveValue('2025-10-10');
  await userEvent.keyboard('{Enter}');
  expect(onchange.mock.calls).toEqual([[valued({ date: '2025-10-10' })]]);
});

test('a day picked in the calendar is given at once, also after typing', async () => {
  const { box, onchange } = await form(spec('date'), { date: '2026-11-16' });
  await box.click({ position: { x: 12, y: 12 } });
  await userEvent.keyboard('1');
  expect(onchange).not.toHaveBeenCalled();
  // `fill` changes the box without a key, as the calendar does.
  await box.click();
  await box.fill('2026-12-01');
  expect(onchange.mock.calls).toEqual([[valued({ date: '2026-12-01' })]]);
});

test('a range waits for both of its days', async () => {
  const { first, last, onchange } = await form(spec('range'));
  await first.fill('2026-11-16');
  expect(onchange).not.toHaveBeenCalled();
  await expect.element(page.getByRole('alert')).not.toBeInTheDocument();
  await last.fill('2026-12-15');
  expect(onchange.mock.calls).toEqual([[valued(RANGE)]]);
  await expect.element(last).toHaveValue('2026-12-15');
  await expect.element(page.getByRole('group', { name: 'Box', exact: true })).toBeVisible();
});

const KEPT = 'the report still uses the earlier days';
test.each([
  ['half filled', '', `fill in both days; ${KEPT}`],
  ['that ends before it starts', '2026-11-15', `the last day is before the first; ${KEPT}`],
  ['without a day after it', '9999-12-31', `the last day is too late; ${KEPT}`],
])('a range %s is not given, and says why', async (_, day, problem) => {
  const { last, onchange } = await form(spec('range'), RANGE);
  await last.fill(day);
  await userEvent.keyboard('{Enter}');
  await expect.element(page.getByRole('alert')).toHaveTextContent(problem);
  await expect.element(last).toHaveAccessibleDescription(problem);
  await expect.element(last).toHaveAttribute('aria-invalid', 'true');
  await expect.element(last).toHaveValue(day);
  expect(onchange).not.toHaveBeenCalled();

  await last.fill('2026-11-16');
  await expect.element(page.getByRole('alert')).not.toBeInTheDocument();
  expect(onchange).toHaveBeenCalledOnce();
});

test.each([
  ['that ends before it starts', '2026-11-15', 'the last day is before the first'],
  ['without days', '2026-11-16', 'the range covers no days'],
])('a given range %s says so', async (_, until, problem) => {
  const { first } = await form(spec('range'), { range: { from: '2026-11-16', until } });
  await expect.element(page.getByRole('alert')).toBeVisible();
  await expect.element(first).toHaveAccessibleDescription(problem);
});

// MARK: Values that are not on offer

test('a choice that is no longer offered still shows', async () => {
  const { box } = await form(spec(CHOICES, { default: DECEMBER }), { choice: '1999-01' });
  await expect.element(box).toHaveDisplayValue('1999-01');
});

test('a tag the ledger lacks still shows until it is cleared', async () => {
  const { box } = await form(spec('tag'), { tag: 'old:tag' });
  await expect.element(box).toHaveDisplayValue('old:tag');
  await page.getByRole('button', { name: 'clear Box' }).click();
  await expect.element(box).toHaveDisplayValue('none');
});

test('an unknown account path stays in the box until another is picked', async () => {
  const { box, onchange } = await form(spec('account'), { account: 'Assets:Gone' });
  await expect.element(box).toHaveValue('Assets:Gone');
  await box.fill('cash');
  await userEvent.keyboard('{Escape}');
  await expect.element(box).toHaveValue('Assets:Gone');
  await box.fill('cash');
  await userEvent.keyboard('{Enter}');
  expect(onchange.mock.calls).toEqual([[valued({ account: 'Assets:Cash' })]]);
  await expect.element(box).toHaveValue('Assets :: Cash');
});

test('a half-typed account gives way to a value from outside', async () => {
  const { box, shown } = await form(spec('account'), { account: 'Assets:Bank' });
  await box.fill('ca');
  shown.values = valued({ account: 'Assets:Cash' });
  await expect.element(box).toHaveValue('Assets :: Cash');
});

test.each([
  ['clears an optional account', false, [[[]]], ''],
  ['leaves a required account', true, [], 'Assets :: Bank'],
])('Enter on an emptied box %s', async (_, required, calls, left) => {
  const { box, onchange } = await form(spec('account', { required }), { account: 'Assets:Bank' });
  await box.fill('');
  await userEvent.keyboard('{Enter}');
  expect(onchange.mock.calls).toEqual(calls);
  await expect.element(box).toHaveValue(left);
  await expect.element(page.getByRole('listbox')).not.toBeInTheDocument();
});

test('the arrow keys still reach the accounts of an empty box', async () => {
  const { box, onchange } = await form(spec('account'));
  await box.click();
  await userEvent.keyboard('{ArrowDown}{Enter}');
  expect(onchange.mock.calls).toEqual([[valued({ account: 'Assets:Bank' })]]);
});

test('a tag is given by its path', async () => {
  const { box, onchange } = await form(spec('tag'));
  await box.selectOptions('person:sam');
  expect(onchange.mock.calls).toEqual([[valued({ tag: 'person:sam' })]]);
});

// MARK: Clearing

const ONES: [string, ReportParamKind, ReportParamValue, ReportParamValue][] = [
  ['text', 'text', { text: 'x' }, { text: 'y' }],
  ['date', 'date', { date: '2026-12-01' }, { date: '2026-12-02' }],
  ['account', 'account', { account: 'Assets:Bank' }, { account: 'Assets:Cash' }],
];

test.each(ONES)('emptying an optional %s removes it', async (_, kind, value) => {
  const { box, onchange } = await form(spec(kind), value);
  await box.fill('');
  await userEvent.click(document.body);
  expect(onchange.mock.calls).toEqual([[[]]]);
});

test.each(ONES)('emptying a required %s puts it back', async (_, kind, value) => {
  const { box, onchange } = await form(spec(kind, { required: true }), value);
  await box.fill('');
  await userEvent.click(document.body);
  await expect.element(box).not.toHaveValue('');
  expect(onchange).not.toHaveBeenCalled();
  await expect.element(page.getByRole('button')).not.toBeInTheDocument();
});

test.each(ONES)(
  'an optional %s that is cleared shows its default and says so',
  async (_, kind, value, fallback) => {
    const { box, onchange } = await form(spec(kind, { default: value }), fallback);
    const mark = page.getByText('default', { exact: true });
    const before = (box.element() as HTMLInputElement).value;
    await expect.element(page.getByRole('button', { name: 'use default for Box' })).toBeVisible();

    await box.fill('');
    await userEvent.click(document.body);
    expect(onchange.mock.calls).toEqual([[[]]]);
    await expect.element(mark).toBeVisible();
    await expect.element(box).not.toHaveValue(before);
    await expect.element(box).not.toHaveValue('');

    // Nothing is left to clear, so the default comes back at once.
    await box.fill('');
    await userEvent.click(document.body);
    await expect.element(box).not.toHaveValue('');
    expect(onchange).toHaveBeenCalledOnce();
  },
);

test.each<[string, Partial<ReportParamSpec>, string[]]>([
  ['none is offered for an optional choice', {}, ['none', 'December', 'November']],
  ['none is not offered beside a default', { default: DECEMBER }, ['December', 'November']],
  ['none is not offered for a required choice', { required: true }, ['December', 'November']],
])('%s', async (_, patch, options) => {
  await form(spec(CHOICES, patch), DECEMBER);
  const offered = page.getByRole('option').elements();
  expect(offered.map(({ textContent }) => textContent?.trim())).toEqual(options);
});

test.each([
  ['a required', true],
  ['an optional', false],
])('%s value equal to its default can give way to the default', async (_, required) => {
  const { onchange } = await form(spec(CHOICES, { required, default: DECEMBER }), DECEMBER);
  const button = page.getByRole('button', { name: 'use default for Box' });
  await button.click();
  expect(onchange.mock.calls).toEqual([[[]]]);
  await expect.element(button).not.toBeInTheDocument();
  await expect.element(page.getByText('default', { exact: true })).toBeVisible();
});
