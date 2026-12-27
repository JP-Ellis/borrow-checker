import '../../app.scss';
import { afterEach, expect, onTestFinished, test, vi } from 'vitest';
import { userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type { TagInfo } from '#lib/api/generated/contract.ts';
import TagPicker from './TagPicker.svelte';

afterEach(() => vi.unstubAllGlobals());

const ALICE = { id: 't1', path: 'person:alice' };
const BOB = { id: 't2', path: 'person:bob' };

/** The picker in a form that remembers what it is told. */
async function picker(...chosen: TagInfo[]) {
  const form = $state({ tags: chosen, known: [ALICE, BOB] as TagInfo[] });
  const screen = await render(TagPicker, {
    get tags() {
      return form.tags;
    },
    get known() {
      return form.known;
    },
    onchange: (tags: TagInfo[]) => {
      form.tags = tags;
    },
    oncreated: (tag: TagInfo) => {
      form.known.push(tag);
    },
  });
  return {
    form,
    input: screen.getByTestId('tag-input'),
    option: (name: string) => screen.getByRole('option', { name }),
    options: screen.getByRole('option'),
    menu: screen.getByRole('listbox'),
    remove: (path: string) => screen.getByRole('button', { name: `remove ${path}` }),
    alert: screen.getByRole('alert'),
  };
}

/** Holds each `create_tag` until the test answers it. */
function server() {
  const { promise, resolve } = Promise.withResolvers<Response>();
  const fetch = vi.fn((_url: string, _init: RequestInit) => promise);
  vi.stubGlobal('fetch', fetch);
  return {
    fetch,
    created: (id: string) => resolve(Response.json({ value: id, warnings: [] })),
    refused: (detail: string) =>
      resolve(Response.json({ kind: 'internal', detail }, { status: 500 })),
  };
}

test('a press chooses a tag, which leaves the open menu, and its chip removes it', async () => {
  const { form, input, option, options, remove } = await picker(ALICE);
  await input.fill('PERSON');
  await expect.element(option(ALICE.path)).not.toBeInTheDocument();

  await option(BOB.path).click();
  expect(form.tags).toEqual([ALICE, BOB]);
  await expect.element(input).toHaveValue('');
  await expect.element(input).toHaveFocus();
  await expect.element(options).not.toBeInTheDocument();

  await remove(ALICE.path).click();
  expect(form.tags).toEqual([BOB]);
});

test('two presses create one tag, and text typed meanwhile stays', async () => {
  const { form, input, option } = await picker();
  const { fetch, created } = server();
  await input.fill(' trip:kyoto ');
  await option('create new "trip:kyoto"').dblClick();
  await input.fill('trip:osaka');
  created('t9');

  await expect.poll(() => form.tags).toEqual([{ id: 't9', path: 'trip:kyoto' }]);
  expect(form.known).toContainEqual({ id: 't9', path: 'trip:kyoto' });
  await expect.element(input).toHaveValue('trip:osaka');
  expect(fetch.mock.calls.map(([url, { body }]) => [url, body])).toEqual([
    ['/rpc/create_tag', '{"path":"trip:kyoto"}'],
  ]);
});

test('a failed creation says so and keeps the text for another try', async () => {
  const { form, input, option, alert } = await picker();
  const create = option('create new "trip:kyoto"');
  server().refused('disk full');
  await input.fill('trip:kyoto');
  await create.click();
  await expect.element(alert).toHaveTextContent('internal error: disk full');
  await expect.element(input).toHaveValue('trip:kyoto');
  expect(form.tags).toEqual([]);

  server().created('t9');
  await create.click();
  await expect.element(input).toHaveValue('');
  await expect.element(alert).not.toBeInTheDocument();
  expect(form.tags).toEqual([{ id: 't9', path: 'trip:kyoto' }]);
});

test('Escape closes the menu before it reaches the form', async () => {
  const { input, menu } = await picker();
  const onEscape = vi.fn();
  document.body.addEventListener('keydown', onEscape);
  onTestFinished(() => document.body.removeEventListener('keydown', onEscape));
  await input.click();
  await expect.element(menu).toBeVisible();

  await userEvent.keyboard('{Escape}');
  await expect.element(menu).not.toBeInTheDocument();
  expect(onEscape).not.toHaveBeenCalled();
  await userEvent.keyboard('{Escape}');
  expect(onEscape).toHaveBeenCalledOnce();
});

test('a press on the menu beside its options keeps it open, and leaving closes it', async () => {
  const { form, input, menu } = await picker();
  await input.click();
  await menu.click({ position: { x: 2, y: 2 } });
  await expect.element(input).toHaveFocus();
  await expect.element(menu).toBeVisible();
  expect(form.tags).toEqual([]);
  await userEvent.tab();
  await expect.element(menu).not.toBeInTheDocument();
});
