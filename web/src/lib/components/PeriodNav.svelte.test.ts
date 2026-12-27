import { afterEach, expect, test, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { IsoDate, Period, SettingsInfo } from '#lib/api/generated/contract.ts';
import type { HistoryMode } from '#lib/stores/filter.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import type { DisplayWindow } from '#lib/url-state.ts';
import PeriodNav from './PeriodNav.svelte';
import WindowNav from './WindowNav.svelte';

afterEach(() => vi.useRealTimers());

const SETTINGS: SettingsInfo = {
  financial_year_start_month: 7,
  financial_year_start_day: 1,
  fortnightly_anchor: null,
  display_commodity: 'AUD',
  db_path: 'ledger.db',
  plugin_paths: [],
  config_file_path: null,
};
const provide = () => provideSettings(settingsStore(SETTINGS));
const MONTHLY: Period = { type: 'monthly' };
const JUNE: DisplayWindow = { kind: 'period', period: MONTHLY, start: '2026-06-01' };

test('the steps move by one period and a new period keeps the place', async () => {
  const shown = $state<{ period: Period; start: IsoDate }>({
    period: MONTHLY,
    start: '2026-01-01',
  });
  const screen = await render(Harness, {
    provide,
    component: PeriodNav,
    with: {
      get period() {
        return shown.period;
      },
      get start() {
        return shown.start;
      },
      onchange: (period: Period, start: IsoDate) => Object.assign(shown, { period, start }),
    },
  });
  const select = screen.getByRole('combobox', { name: 'period' });
  await expect.element(screen.getByText('January 2026')).toBeVisible();

  await screen.getByRole('button', { name: 'previous period' }).click();
  await expect.element(screen.getByText('December 2025')).toBeVisible();
  await screen.getByRole('button', { name: 'next period' }).click();
  await expect.element(screen.getByText('January 2026')).toBeVisible();

  await select.selectOptions('Financial Year');
  await expect.element(screen.getByText('FY 2025–26')).toBeVisible();
  await expect.element(select).toHaveValue('financial_year');
  expect(shown.start).toBe('2025-07-01');
});

/** The navigator on `window`, and each change it reports. */
async function windowNav(window: DisplayWindow, props: object = {}) {
  const form = $state({ window });
  const changes: [DisplayWindow, HistoryMode][] = [];
  const screen = await render(Harness, {
    provide,
    component: WindowNav,
    with: {
      get window() {
        return form.window;
      },
      onchange: (next: DisplayWindow, history: HistoryMode) => {
        changes.push([next, history]);
        form.window = next;
      },
      ...props,
    },
  });
  return {
    changes,
    select: screen.getByRole('combobox', { name: 'period' }),
    buttons: screen.getByRole('button'),
    next: screen.getByRole('button', { name: 'next period' }),
    latest: screen.getByRole('button', { name: 'latest period' }),
  };
}

test('a step replaces the history entry and a choice adds one', async () => {
  const { changes, select, next, buttons } = await windowNav(JUNE);
  await next.click();
  await select.selectOptions('Calendar Year');
  await select.selectOptions('All time');
  await expect.element(buttons).not.toBeInTheDocument();
  expect(changes).toEqual([
    [{ ...JUNE, start: '2026-07-01' }, 'replace'],
    [{ kind: 'period', period: { type: 'calendar_year' }, start: '2026-01-01' }, 'push'],
    [{ kind: 'all_time' }, 'push'],
  ]);
});

test('a period chosen from all time holds today', async () => {
  vi.useFakeTimers({ toFake: ['Date'], now: new Date(2026, 1, 28, 23, 59) });
  const { changes, select } = await windowNav({ kind: 'all_time' });
  await expect.element(select).toHaveValue('all_time');
  await select.selectOptions('Monthly');
  expect(changes).toEqual([[{ ...JUNE, start: '2026-02-01' }, 'push']]);
});

test('the jump to the latest period waits while it is busy', async () => {
  const run = vi.fn();
  const latest = $state({ run, busy: false });
  const nav = await windowNav(JUNE, { latest });
  await nav.latest.click();
  expect(run).toHaveBeenCalledOnce();
  latest.busy = true;
  await expect.element(nav.latest).toBeDisabled();
  await expect.element(nav.next).toBeEnabled();
});

test('a disabled navigator takes no press', async () => {
  const { buttons, select } = await windowNav(JUNE, { disabled: true });
  for (const button of await buttons.all()) await expect.element(button).toBeDisabled();
  await expect.element(select).toBeDisabled();
});
