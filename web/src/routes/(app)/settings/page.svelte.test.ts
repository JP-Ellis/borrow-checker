import { afterEach, describe, expect, test, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { AccountEntry } from '#lib/account-links.ts';
import type { AccountDetail, CommodityInfo } from '#lib/api/generated/contract.ts';
import Settings from '#lib/settings/Settings.svelte';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { assetNode, detailOf } from '#lib/testing/accounts.ts';
import { BACKUP_SETTINGS, backup } from '#lib/testing/backup.ts';
import { commodity } from '#lib/testing/definitions.ts';
import Harness from '#lib/testing/Harness.svelte';
import { SETTINGS } from '#lib/testing/settings.ts';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const success = (value: unknown) => Response.json({ value, warnings: [] });
const failure = (kind: string, detail: string) =>
  Response.json({ kind, detail }, { status: kind === 'internal' ? 500 : 422 });
/** The answer of a proxy whose server has gone. */
const badGateway = () => new Response('Bad Gateway', { status: 502 });

const USD = commodity('USD', '$', { aliases: ['US$'], name: 'US Dollar', exchange: 'FX' });
const NAD = commodity('NAD', 'N$');

type Reply = (args: never) => Response | Promise<Response>;

/** The settings page over `replies`, which a test can change between requests. */
async function settingsPage(
  section: string,
  replies: Record<string, Reply>,
  entry: AccountEntry | null = null,
) {
  const all: typeof replies = {
    list_currencies: () => success([NAD, USD]),
    get_backup_settings: () => success(BACKUP_SETTINGS),
    list_backups: () => success([]),
    list_tags: () => success([]),
    ...replies,
  };
  const calls: [command: string, args: unknown][] = [];
  vi.stubGlobal('fetch', async (url: string, { body }: { body: string }) => {
    const command = url.replace('/rpc/', '');
    const args = JSON.parse(body) as never;
    calls.push([command, args]);
    return all[command]?.(args) ?? failure('internal', `no reply for ${command}`);
  });
  const refreshed: string[] = [];
  const writes = new WriteEpoch();
  const toasts = new ToastStore();
  const onentered = vi.fn();
  const screen = await render(Harness, {
    provide: () => {
      provideSettings(settingsStore(SETTINGS));
      provideCatalog({
        snapshot: null,
        failed: false,
        refresh: () => void refreshed.push('catalog'),
      });
      provideCurrencies({ list: [NAD, USD], refresh: () => void refreshed.push('currencies') });
      provideWriteEpoch(writes);
      provideToasts(toasts);
    },
    component: Settings,
    with: { wanted: section, backup: null, entry, onentered },
  });
  return {
    screen,
    replies: all,
    refreshed,
    writes,
    toasts,
    onentered,
    /** The arguments of each call of `command`. */
    sent: (command: string) => calls.filter(([name]) => name === command).map(([, args]) => args),
  };
}

type Screen = Awaited<ReturnType<typeof settingsPage>>['screen'];

/** Two clicks in one task, before the first can disable the button. */
function clickTwice(button: Element) {
  (button as HTMLElement).click();
  (button as HTMLElement).click();
}

/** The code of each currency listed, as its box holds it. */
const codes = (screen: Screen) =>
  screen
    .getByTestId('currency-code')
    .elements()
    .map((input) => (input as HTMLInputElement).value);

describe('currencies', () => {
  test('a failed load says why and offers no table', async () => {
    const { screen } = await settingsPage('currencies', {
      list_currencies: () => failure('internal', 'boom'),
    });

    await expect
      .element(screen.getByText('Error loading currencies: internal error: boom'))
      .toBeVisible();
    await expect.element(screen.getByRole('table')).not.toBeInTheDocument();
  });

  test('a save patches the edited fields alone, once, and refreshes what they change', async () => {
    let stored: CommodityInfo[] = [NAD, USD];
    const { screen, sent, refreshed, writes } = await settingsPage('currencies', {
      list_currencies: () => success(stored),
      patch_commodity: () => {
        const saved = { ...USD, symbol: 'U$', aliases: ['Y'] };
        stored = [NAD, saved];
        return success(saved);
      },
    });
    const symbol = screen.getByRole('textbox', { name: 'symbol of USD' });
    await symbol.fill('U$');
    await screen.getByRole('button', { name: 'Remove alias US$' }).click();
    await screen.getByRole('textbox', { name: 'new alias of USD' }).fill('Y');
    await screen
      .getByRole('textbox', { name: 'new alias of USD' })
      .element()
      .dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await expect.element(screen.getByText('1 unsaved change')).toBeVisible();

    clickTwice(screen.getByTestId('currency-save').element());

    await expect.element(screen.getByTestId('currency-savebar')).not.toBeVisible();
    expect(sent('patch_commodity')).toEqual([
      { id: 'USD', patch: { symbol: 'U$', add_aliases: ['Y'], remove_aliases: ['US$'] } },
    ]);
    await expect.element(symbol).toHaveValue('U$');
    expect(refreshed).toEqual(['currencies', 'catalog']);
    expect(writes.value).toBe(1);
  });

  test('writes that fail stay staged beside the ones that land', async () => {
    let stored = [NAD, USD];
    const { screen, replies, sent } = await settingsPage('currencies', {
      list_currencies: () => success(stored),
      patch_commodity: () => failure('internal', 'disk full'),
      create_currency: ({ info }: { info: CommodityInfo }) => {
        const saved = { ...info, id: 'nzd' };
        stored = [...stored, saved];
        return success(saved);
      },
    });
    const symbol = screen.getByRole('textbox', { name: 'symbol of USD' });
    await symbol.fill('U$');
    await screen.getByTestId('currency-add').click();
    await screen.getByTestId('currency-code').last().fill('nzd');
    await screen.getByTestId('currency-save').click();

    await expect.element(screen.getByText('USD: internal error: disk full')).toBeVisible();
    await expect.element(symbol).toHaveValue('U$');
    await expect.element(screen.getByText('1 unsaved change')).toBeVisible();
    expect(sent('create_currency')).toMatchObject([{ info: { code: 'NZD' } }]);
    expect(codes(screen)).toEqual(['NAD', 'USD', 'NZD']);

    replies.patch_commodity = () => success({ ...USD, symbol: 'U$' });
    await screen.getByTestId('currency-save').click();
    await expect.element(screen.getByTestId('currency-banner')).not.toBeInTheDocument();
    expect(sent('create_currency')).toHaveLength(1);
  });

  test('a new currency whose save got no answer is not offered again once it is listed', async () => {
    let stored = [USD];
    const { screen } = await settingsPage('currencies', {
      list_currencies: () => success(stored),
      create_currency: () => {
        stored = [USD, commodity('NZD', null)];
        return badGateway();
      },
    });
    await screen.getByTestId('currency-add').click();
    await screen.getByTestId('currency-code').last().fill('NZD');
    await screen.getByTestId('currency-save').click();

    await expect.element(screen.getByText(/^NZD: no answer came/)).toBeVisible();
    await expect.element(screen.getByTestId('currency-savebar')).not.toBeVisible();
    expect(codes(screen)).toEqual(['USD', 'NZD']);
  });

  test('a save that fails after the user has left says so in a toast', async () => {
    const held = Promise.withResolvers<Response>();
    const { screen, toasts } = await settingsPage('currencies', {
      patch_commodity: () => held.promise,
    });
    await screen.getByRole('textbox', { name: 'symbol of USD' }).fill('U$');
    await screen.getByTestId('currency-save').click();
    await screen.getByTestId('settings-nav-general').click();

    held.resolve(failure('internal', 'disk full'));

    await expect
      .poll(() => toasts.items.map(({ message }) => message))
      .toEqual(['USD: internal error: disk full']);
  });
});

describe('accounts', () => {
  const PATH = { commodity_codes: ['USD'] };
  const JAR = detailOf(assetNode('Jar'), PATH);
  const BOAT = detailOf(assetNode('Boat'), PATH);

  /** A server that holds `stored` and writes to it. */
  function ledger(stored: AccountDetail[]) {
    const update = (id: string, patch: object) => {
      stored = stored.map((account) =>
        account.id === id
          ? { ...account, ...patch, event_count: account.event_count + 1 }
          : account,
      );
      return success(stored.find((account) => account.id === id));
    };
    const create = (args: { name: string; parent_id: string | null }) => {
      const made = detailOf(assetNode(args.name), { parent_id: args.parent_id });
      stored = [...stored, made];
      return success(made);
    };
    return {
      update,
      create,
      replies: {
        list_account_details: () => success(stored),
        update_account: ({ id, patch }: { id: string; patch: object }) => update(id, patch),
        create_account: create,
      } as Record<string, Reply>,
    };
  }

  const row = (screen: Screen, name: string) => screen.getByRole('row', { name, exact: true });
  const box = (screen: Screen, name: string, label: string) =>
    row(screen, name).getByRole('textbox', { name: label, exact: true });
  const save = (screen: Screen) => screen.getByTestId('accounts-save');

  test('a failed load says why and offers no table', async () => {
    const { screen } = await settingsPage('accounts', {
      list_account_details: () => failure('internal', 'boom'),
    });

    await expect
      .element(screen.getByText('Failed to load accounts: internal error: boom'))
      .toBeVisible();
    await expect.element(screen.getByRole('table')).not.toBeInTheDocument();
  });

  test('a double click sends one patch of the edited fields and refreshes the accounts', async () => {
    const { screen, sent, refreshed, writes } = await settingsPage(
      'accounts',
      ledger([JAR]).replies,
    );
    await box(screen, 'Jar', 'name').fill('Tin');
    await expect.element(save(screen)).toHaveTextContent('save 1 change');

    clickTwice(save(screen).element());

    await expect.element(row(screen, 'Tin')).toBeVisible();
    await expect.element(screen.getByTestId('accounts-savebar')).not.toBeVisible();
    expect(sent('update_account')).toEqual([
      { id: 'jar', expected_events: 1, patch: { name: 'Tin' } },
    ]);
    expect(refreshed).toEqual(['catalog']);
    expect(writes.value).toBe(1);
  });

  test('of several edits, exactly those that fail stay staged', async () => {
    const { replies, update, create } = ledger([JAR, BOAT]);
    const page = await settingsPage('accounts', {
      ...replies,
      update_account: ({ id, patch }: { id: string; patch: object }) =>
        id === 'jar' ? failure('internal', 'disk full') : update(id, patch),
      create_account: (args: { name: string; parent_id: null }) =>
        args.name === 'Kite' ? failure('validation', 'sibling clash') : create(args),
    });
    const { screen, sent } = page;
    await box(screen, 'Jar', 'description').fill('Coins');
    await box(screen, 'Boat', 'description').fill('Dinghy');
    for (const [i, name] of ['Kite', 'Raft'].entries()) {
      await screen.getByRole('button', { name: '+ add account' }).click();
      const draft = screen.getByTestId('account-draft').nth(i);
      await draft.getByRole('textbox', { name: 'name', exact: true }).fill(name);
      await draft.getByRole('combobox', { name: 'type', exact: true }).selectOptions('asset');
    }
    await save(screen).click();

    await expect.element(save(screen)).toHaveTextContent('save 2 changes');
    await expect
      .element(row(screen, 'Jar').getByRole('alert'))
      .toHaveTextContent('internal error: disk full');
    await expect.element(box(screen, 'Jar', 'description')).toHaveValue('Coins');
    await expect.element(row(screen, 'Raft')).toBeVisible();
    const kite = screen.getByTestId('account-draft');
    await expect
      .element(kite.getByRole('alert'))
      .toHaveTextContent('validation error: sibling clash');

    Object.assign(page.replies, replies);
    await save(screen).click();
    await expect.element(screen.getByTestId('accounts-savebar')).not.toBeVisible();
    expect(sent('update_account')).toHaveLength(3);
    expect(sent('create_account')).toHaveLength(3);
  });

  test('a refused cost blocks its own row, says why and is sent once it reads', async () => {
    const { screen, sent } = await settingsPage('accounts', ledger([JAR, BOAT]).replies);
    await row(screen, 'Boat').getByText('Asset details').click();
    const cost = box(screen, 'Boat', 'cost');
    await cost.fill('A$12');
    await box(screen, 'Jar', 'name').fill('Tin');
    await save(screen).click();

    await expect.element(row(screen, 'Tin')).toBeVisible();
    await expect.element(row(screen, 'Boat').getByRole('alert')).toBeVisible();
    await expect.element(cost).toHaveValue('A$12');
    expect(sent('update_account')).toHaveLength(1);

    await cost.fill('12,000');
    await save(screen).click();
    await expect.element(screen.getByTestId('accounts-savebar')).not.toBeVisible();
    expect(sent('update_account')[1]).toEqual({
      id: 'boat',
      expected_events: 1,
      patch: { acquisition: { date: null, cost: '12000', depreciation_policy: null } },
    });
  });

  test('a new account whose save got no answer is not offered again once it is listed', async () => {
    const { replies, create } = ledger([JAR]);
    const { screen } = await settingsPage(
      'accounts',
      {
        ...replies,
        create_account: (args: { name: string; parent_id: string }) => {
          create(args);
          return badGateway();
        },
      },
      { draft: { type: null, parent: 'jar' }, focus: null },
    );
    const draft = screen.getByTestId('account-draft');
    await draft.getByRole('textbox', { name: 'name', exact: true }).fill('Coins');
    await save(screen).click();

    await expect.element(row(screen, 'Coins')).toBeVisible();
    await expect.element(draft).not.toBeInTheDocument();
    await expect.element(screen.getByTestId('accounts-savebar')).not.toBeVisible();
  });

  test('an edit whose save got no answer stays staged and says so', async () => {
    const { replies } = ledger([JAR]);
    const { screen } = await settingsPage('accounts', { ...replies, update_account: badGateway });
    await box(screen, 'Jar', 'name').fill('Tin');
    await save(screen).click();

    await expect
      .element(row(screen, 'Jar').getByText(/^no answer came, so it may have been changed/))
      .toBeVisible();
    await expect.element(box(screen, 'Jar', 'name')).toHaveValue('Tin');
  });

  test('what is typed while a save runs stays staged', async () => {
    const { replies, update } = ledger([JAR]);
    const held = Promise.withResolvers<void>();
    const { screen } = await settingsPage('accounts', {
      ...replies,
      update_account: async ({ id, patch }: { id: string; patch: object }) => {
        await held.promise;
        return update(id, patch);
      },
    });
    await box(screen, 'Jar', 'name').fill('Tin');
    await save(screen).click();
    await box(screen, 'Jar', 'description').fill('Coins');
    held.resolve();

    await expect.element(row(screen, 'Tin')).toBeVisible();
    await expect.element(box(screen, 'Tin', 'description')).toHaveValue('Coins');
    await expect.element(save(screen)).toHaveTextContent('save 1 change');
  });

  test('a new account listed before its save answers shows once', async () => {
    const { replies, create } = ledger([JAR]);
    const held = Promise.withResolvers<void>();
    const { screen, sent } = await settingsPage(
      'accounts',
      {
        ...replies,
        create_account: async (args: { name: string; parent_id: string }) => {
          const reply = create(args);
          await held.promise;
          return reply;
        },
      },
      { draft: { type: null, parent: 'jar' }, focus: null },
    );
    const draft = screen.getByTestId('account-draft');
    await draft.getByRole('textbox', { name: 'name', exact: true }).fill('Coins');
    await save(screen).click();
    window.dispatchEvent(new FocusEvent('focus'));
    await expect.element(row(screen, 'Coins')).toBeVisible();
    held.resolve();

    await expect.element(draft).not.toBeInTheDocument();
    await expect.element(row(screen, 'Coins')).toBeVisible();
    expect(sent('create_account')).toHaveLength(1);
  });

  test('a save that fails after the user has left says so in a toast', async () => {
    const held = Promise.withResolvers<Response>();
    const { screen, toasts } = await settingsPage('accounts', {
      ...ledger([JAR]).replies,
      update_account: () => held.promise,
    });
    await box(screen, 'Jar', 'name').fill('Tin');
    await save(screen).click();
    await screen.getByTestId('settings-nav-general').click();

    held.resolve(failure('internal', 'disk full'));

    await expect
      .poll(() => toasts.items.map(({ message }) => message))
      .toEqual(['Jar: internal error: disk full']);
  });

  test('a double click reopens an account once', async () => {
    const { replies, update } = ledger([{ ...JAR, closed_on: '2025-06-30' }]);
    const { screen, sent } = await settingsPage('accounts', {
      ...replies,
      reopen_account: ({ id }: { id: string }) => {
        update(id, { closed_on: null });
        return success(null);
      },
    });

    const reopen = row(screen, 'Jar').getByRole('button', { name: 'reopen' });
    await expect.element(reopen).toBeEnabled();
    clickTwice(reopen.element());

    await expect.element(row(screen, 'Jar').getByRole('button', { name: 'close…' })).toBeEnabled();
    expect(sent('reopen_account')).toEqual([{ id: 'jar' }]);
  });

  test('a link to an account focuses its row once and is then spent', async () => {
    const { screen, onentered } = await settingsPage('accounts', ledger([BOAT, JAR]).replies, {
      draft: null,
      focus: 'jar',
    });

    await expect.element(box(screen, 'Jar', 'name')).toHaveFocus();
    await expect.element(row(screen, 'Jar')).toHaveAttribute('aria-current', 'true');
    expect(onentered).toHaveBeenCalledOnce();
  });
});

const MANUAL = backup('manual', '20260703-091500000');

describe('backup', () => {
  test('failed loads say why', async () => {
    const { screen } = await settingsPage('backup', {
      get_backup_settings: () => failure('internal', 'boom'),
      list_backups: () => failure('internal', 'bang'),
    });

    await expect
      .element(screen.getByText('Error loading the backup settings: internal error: boom'))
      .toBeVisible();
    await expect
      .element(screen.getByText('Error loading the backups: internal error: bang'))
      .toBeVisible();
  });

  test('a limit that is no whole number blocks Save, and a corrected one saves', async () => {
    const { screen, sent } = await settingsPage('backup', {
      update_backup_settings: () => success(null),
    });
    const count = screen.getByRole('textbox', { name: 'Keep newest (count)' });
    const save = screen.getByTestId('backup-save');
    await count.fill('1.5');
    await expect.element(save).toBeDisabled();
    await expect.element(screen.getByText(/^Not a whole number/)).toBeVisible();

    await count.fill('7');
    clickTwice(save.element());

    await expect.element(screen.getByTestId('backup-savebar')).not.toBeVisible();
    expect(sent('update_backup_settings')).toEqual([
      { settings: { ...BACKUP_SETTINGS, retain_count: 7 } },
    ]);
    await expect.element(count).toHaveValue('7');
  });

  test('a double click makes one backup and lists it', async () => {
    let listed = [] as (typeof MANUAL)[];
    const { screen, sent } = await settingsPage('backup', {
      list_backups: () => success(listed),
      backup_database: () => {
        listed = [MANUAL];
        return success(MANUAL);
      },
    });
    await expect.element(screen.getByText('No backups yet.')).toBeVisible();

    clickTwice(screen.getByTestId('backup-create').element());

    await expect.element(screen.getByText('1.0 KB')).toBeVisible();
    expect(sent('backup_database')).toHaveLength(1);
  });

  test('a deleted backup goes even when the list does not load again', async () => {
    const { screen, replies, sent } = await settingsPage('backup', {
      list_backups: () => success([MANUAL]),
      delete_backup: () => success(null),
    });
    await screen.getByTestId('backup-delete').click();
    replies.list_backups = () => failure('internal', 'bang');
    clickTwice(screen.getByTestId('backup-delete-confirm').element());

    await expect.element(screen.getByText(/internal error: bang$/)).toBeVisible();
    expect(screen.getByRole('listitem').elements()).toHaveLength(0);
    expect(sent('delete_backup')).toEqual([{ file_name: MANUAL.file_name }]);
  });

  /** Asks for a restore of the one backup and confirms it with a double click. */
  async function restore(reply: Reply, server: Reply) {
    const opened = await settingsPage('backup', {
      list_backups: () => success([MANUAL]),
      restore_database: reply,
      get_settings: server,
    });
    await opened.screen.getByTestId('backup-restore').click();
    expect(opened.sent('restore_database')).toEqual([]);
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] });
    clickTwice(opened.screen.getByTestId('backup-restore-confirm').element());
    await vi.advanceTimersByTimeAsync(0);
    expect(opened.sent('restore_database')).toEqual([{ path: MANUAL.path }]);
    return opened;
  }

  test.each<[string, Reply]>([
    ['is down', badGateway],
    ['holds every request open', () => new Promise(() => {})],
  ])('a restore says so when the server %s', async (_, server) => {
    const { screen } = await restore(() => success(null), server);
    const text = () => screen.container.textContent;
    expect(text()).toContain('Restoring… the page will reload');
    const button = () => screen.getByTestId('backup-restore').element();
    expect(button()).toHaveProperty('disabled', true);

    await vi.advanceTimersByTimeAsync(70_000);

    expect(text()).toContain('The server has not come back.');
    expect(text()).not.toContain('Restoring…');
    expect(button()).toHaveProperty('disabled', false);
  });

  test.each<[string, Reply, string]>([
    ['refused', () => failure('validation', 'not a backup'), 'not a backup'],
    ['given no answer', badGateway, 'the restore may have started'],
  ])('a restore that is %s says so and waits for no server', async (_, reply, message) => {
    const { screen, sent } = await restore(reply, () => success(SETTINGS));

    await vi.advanceTimersByTimeAsync(70_000);

    expect(screen.container.textContent).toContain(message);
    expect(sent('get_settings')).toEqual([]);
  });
});
