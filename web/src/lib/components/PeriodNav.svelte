<script lang="ts">
import type { IsoDate, Period } from '#lib/api/generated/contract.ts';
import { periodFromName, periodName, periodOptions } from '#lib/period.ts';
import { useSettings } from '#lib/stores/settings.svelte.ts';
import { periodWindow, stepWindow, windowLabel } from '#lib/wasm.ts';
import PeriodChrome from './PeriodChrome.svelte';

interface Props {
  period: Period;
  /** The first day of the window shown. */
  start: IsoDate;
  onchange: (period: Period, start: IsoDate) => void;
  /** Narrows the label. */
  compact?: boolean;
}

/**
 * Steps a window one period at a time and changes the period. A new period
 * shows the window that holds the old one's first day.
 */
const { period, start, onchange, compact = false }: Props = $props();

const { periodDefaults } = useSettings();

function select(name: string) {
  const chosen = periodFromName(name, periodDefaults);
  if (chosen !== null) onchange(chosen, periodWindow(chosen, start).start);
}
</script>

<PeriodChrome
  label={windowLabel(period, start)}
  selected={periodName(period)}
  options={periodOptions(periodDefaults)}
  onstep={(forward) => onchange(period, stepWindow(period, start, forward))}
  onselect={select}
  {compact}
/>
