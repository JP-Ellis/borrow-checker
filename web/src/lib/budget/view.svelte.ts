import { createContext } from 'svelte';
import type { IsoDate, Period } from '#lib/api/generated/contract.ts';
import { today } from '#lib/period.ts';
import { periodWindow } from '#lib/wasm.ts';

const MONTHLY: Period = { type: 'monthly' };

/** What the budget page shows and how. It opens on the current month. */
export class BudgetView {
  period = $state.raw<Period>(MONTHLY);
  /** The first day of the window shown. */
  start = $state<IsoDate>(periodWindow(MONTHLY, today()).start);
  /** Whether an actual reads as a percentage of its target, paced to today. */
  percentages = $state(false);
  /** The row whose detail is open, by id. */
  open = $state<string | null>(null);

  readonly show = (period: Period, start: IsoDate): void => {
    this.period = period;
    this.start = start;
  };

  readonly toggle = (row: string): void => {
    this.open = this.open === row ? null : row;
  };
}

export const [useBudgetView, provideBudgetView] = createContext<BudgetView>();
