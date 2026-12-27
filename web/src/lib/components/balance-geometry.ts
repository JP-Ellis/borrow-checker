import type { DecimalString } from '#lib/api/generated/contract.ts';
import { compareDecimals, fraction } from '#lib/wasm.ts';

/** The ends of a balance axis, `lo ≤ 0 ≤ hi`. */
export type BalanceAxis = readonly [lo: DecimalString, hi: DecimalString];

/** Percentages of the cell width. */
export interface BarGeometry {
  /** Position of the zero line. */
  zero: number;
  /** Left edge of the bar. */
  left: number;
  /** Width of the bar. */
  width: number;
}

const NOTHING = '0' as DecimalString;

/**
 * Places `value` on the axis. A positive value fills rightward from the zero
 * line, a negative one leftward. A value beyond the axis stops at the cell's
 * edge, and an axis of no length draws no bar.
 */
export function barGeometry(value: DecimalString, [lo, hi]: BalanceAxis): BarGeometry {
  // The lengths below are in units of one end, since only ratios leave
  // `bc-wasm` as numbers.
  const unit = compareDecimals(hi, NOTHING) > 0 ? hi : lo;
  const inUnits = (amount: DecimalString) => Math.abs(fraction(amount, unit) ?? 0);
  const below = inUnits(lo);
  const span = below + inUnits(hi);
  if (span === 0) return { zero: 0, left: 0, width: 0 };

  const percent = (length: number) => Math.min((length / span) * 100, 100);
  const zero = percent(below);
  const length = percent(inUnits(value));
  if (compareDecimals(value, NOTHING) < 0) {
    const left = Math.max(zero - length, 0);
    return { zero, left, width: zero - left };
  }
  return { zero, left: zero, width: Math.min(length, 100 - zero) };
}
