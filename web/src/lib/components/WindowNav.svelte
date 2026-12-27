<script lang="ts">
import {
  type PeriodOption,
  periodFromName,
  periodName,
  periodOptions,
  today,
} from '#lib/period.ts';
import type { HistoryMode } from '#lib/stores/filter.svelte.ts';
import { useSettings } from '#lib/stores/settings.svelte.ts';
import { type DisplayWindow, latestWindow } from '#lib/url-state.ts';
import { stepWindow, windowLabel } from '#lib/wasm.ts';
import PeriodChrome from './PeriodChrome.svelte';

interface Props {
  window: DisplayWindow;
  /** A step replaces the history entry. A choice from the list adds one. */
  onchange: (window: DisplayWindow, history: HistoryMode) => void;
  /** Adds a button that jumps to the latest period. All time has none. */
  latest?: { run: () => void; busy: boolean };
  /** Narrows the label. */
  compact?: boolean;
  disabled?: boolean;
}

/**
 * `PeriodNav` with an "All time" entry. A period chosen from all time shows the
 * window that holds today.
 */
const { window, onchange, latest, compact = false, disabled = false }: Props = $props();

const { periodDefaults } = useSettings();
const ALL_TIME: PeriodOption = ['all_time', 'All time'];

function step(forward: boolean) {
  if (window.kind === 'all_time') return;
  const { period, start } = window;
  onchange({ kind: 'period', period, start: stepWindow(period, start, forward) }, 'replace');
}

function select(name: string) {
  const period = periodFromName(name, periodDefaults);
  if (period === null) {
    onchange({ kind: 'all_time' }, 'push');
  } else {
    onchange(latestWindow(period, window.kind === 'period' ? window.start : today()), 'push');
  }
}
</script>

<PeriodChrome
  label={window.kind === 'period' ? windowLabel(window.period, window.start) : null}
  selected={window.kind === 'period' ? periodName(window.period) : ALL_TIME[0]}
  options={[ALL_TIME, ...periodOptions(periodDefaults)]}
  onstep={step}
  onselect={select}
  {latest}
  {compact}
  {disabled}
/>
