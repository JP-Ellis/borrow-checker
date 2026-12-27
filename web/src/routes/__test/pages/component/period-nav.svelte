<script lang="ts">
import type { IsoDate, Period } from '#lib/api/generated/contract.ts';
import PeriodNav from '#lib/components/PeriodNav.svelte';
import WindowNav from '#lib/components/WindowNav.svelte';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import type { DisplayWindow } from '#lib/url-state.ts';

// The anchor puts "Fortnightly" on offer.
provideSettings(
  settingsStore({
    financial_year_start_month: 7,
    financial_year_start_day: 1,
    fortnightly_anchor: '2026-03-02',
    display_commodity: 'AUD',
    db_path: 'borrow-checker.db',
    plugin_paths: [],
    config_file_path: null,
  }),
);

let shown = $state.raw<{ period: Period; start: IsoDate }>({
  period: { type: 'monthly' },
  start: '2026-06-01',
});
let allTime = $state.raw<DisplayWindow>({ kind: 'all_time' });
let inPeriod = $state.raw<DisplayWindow>({
  kind: 'period',
  period: { type: 'monthly' },
  start: '2026-06-01',
});

function show(period: Period, start: IsoDate) {
  shown = { period, start };
}
</script>

<div class="showcase">
  <h2>PeriodNav — default</h2>
  <PeriodNav {...shown} onchange={show} />
  <h2>PeriodNav — compact</h2>
  <PeriodNav {...shown} onchange={show} compact />
  <h2>WindowNav — all time default</h2>
  <WindowNav
    window={allTime}
    onchange={(next) => {
      allTime = next;
    }}
  />
  <h2>WindowNav — period</h2>
  <WindowNav
    window={inPeriod}
    onchange={(next) => {
      inPeriod = next;
    }}
    compact
  />
</div>

<style lang="scss">
.showcase {
  padding: var(--bc-space-6);
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-6);
}
</style>
