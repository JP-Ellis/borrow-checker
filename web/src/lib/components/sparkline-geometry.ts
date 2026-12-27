import type { DecimalString } from '#lib/api/generated/contract.ts';
import { compareDecimals, fraction } from '#lib/wasm.ts';

/**
 * Where each value sits between the least and the greatest of all the series:
 * 0 at the bottom of the chart, 1 at the top. The series share one scale, so
 * their heights compare. Values that are all equal sit halfway.
 *
 * No value may be negative.
 */
export function heights(...series: readonly (readonly DecimalString[])[]): number[][] {
  const sorted = series.flat().sort(compareDecimals);
  const [least, greatest] = [sorted[0], sorted.at(-1)];
  if (least === undefined || greatest === undefined) return series.map(() => []);

  const share = (value: DecimalString) => fraction(value, greatest) ?? 0;
  const floor = share(least);
  const height = (value: DecimalString) =>
    floor === share(greatest) ? 0.5 : (share(value) - floor) / (1 - floor);
  return series.map((values) => values.map(height));
}

/** A position in the chart's own units. */
export interface Point {
  readonly x: number;
  readonly y: number;
}

/** Spreads `heights` evenly over `width`, between `top` and `bottom`. A lone one is centred. */
export function plot(
  heights: readonly number[],
  { width, top, bottom }: { width: number; top: number; bottom: number },
): Point[] {
  const steps = heights.length - 1;
  return heights.map((height, i) => ({
    x: steps === 0 ? width / 2 : (i / steps) * width,
    y: bottom - height * (bottom - top),
  }));
}

/** The `points` attribute of a line. */
export function linePoints(points: readonly Point[]): string {
  return points.map(({ x, y }) => `${x.toFixed(2)},${y.toFixed(2)}`).join(' ');
}

/** The `points` attribute of the area between a line and `bottom`. */
export function areaPoints(points: readonly Point[], bottom: number): string {
  const [first, last] = [points[0], points.at(-1)];
  if (first === undefined || last === undefined) return '';
  return linePoints([...points, { x: last.x, y: bottom }, { x: first.x, y: bottom }]);
}
