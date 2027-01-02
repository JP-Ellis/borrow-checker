/**
 * Where a chart's marks sit. The bars, lines and slices share the view box
 * `0 0 100 60`, whose plot runs from `y = 4` to `y = 52`.
 */
import type { ChartScale } from '#lib/wasm.ts';

const TOP = 4;
const BOTTOM = 52;

/** The `y` of a fraction of the plot's height, where 0 is the bottom. */
export function plotY(height: number): number {
  return BOTTOM - height * (BOTTOM - TOP);
}

// MARK: Bars

/** The share of a position's slot that its bars leave empty. */
const SLOT_GAP = 0.2;

export interface BarRect {
  series: number;
  point: number;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The 2px between two stacked bars, as the plot draws a unit 3px high. */
const STACK_GAP = 2 / 3;

/**
 * One bar per point of each series, side by side or `stacked` in one column. A
 * stacked bar gives up to half its height to the gap below it, or above it when
 * it is negative. Its far end stays on its value.
 */
export function barRects({ spans, zero }: ChartScale, stacked: boolean): BarRect[] {
  return spans.flatMap((points, series) => {
    const slot = 100 / points.length;
    const width = (slot * (1 - SLOT_GAP)) / (stacked ? 1 : spans.length);
    const offset = (slot * SLOT_GAP) / 2 + (stacked ? 0 : series * width);
    return points.map(({ from, to }, point) => {
      const y = plotY(Math.max(from, to));
      const height = plotY(Math.min(from, to)) - y;
      const gap = from === zero ? 0 : Math.min(STACK_GAP, height / 2);
      return {
        series,
        point,
        x: point * slot + offset,
        y: to < from ? y + gap : y,
        width,
        height: height - gap,
      };
    });
  });
}

// MARK: Lines

const pointList = (points: readonly (readonly [x: number, y: number])[]) =>
  points.map(([x, y]) => `${x.toFixed(2)},${y.toFixed(2)}`).join(' ');

/** A line through the middle of each position's slot. A lone point spans its slot. */
function line(spans: readonly { to: number }[]): [x: number, y: number][] {
  const [only] = spans;
  if (only !== undefined && spans.length === 1) {
    return [
      [0, plotY(only.to)],
      [100, plotY(only.to)],
    ];
  }
  return spans.map(({ to }, i) => [((i + 0.5) * 100) / spans.length, plotY(to)]);
}

/** The `points` of a series' line. */
export function linePoints(spans: readonly { to: number }[]): string {
  return pointList(line(spans));
}

/** The `points` of the area between a series' line and the `zero` line. */
export function areaPoints(spans: readonly { to: number }[], zero: number): string {
  const top = line(spans);
  const base = top.toReversed().map(([x]) => [x, plotY(zero)] as const);
  return pointList([...top, ...base]);
}

const DASHES = ['none', '8 4', '2 4', '10 4 2 4', '20 4', '10 4 2 4 2 4', '2 9'];

/**
 * The dash pattern of the series at `index` of its chart. A line's colour
 * follows the place of its label in the whole report, so two lines of one chart
 * can share a colour. The first seven never share their dashes.
 */
export function lineDash(index: number): string {
  return DASHES[index % DASHES.length] ?? 'none';
}

// MARK: Shares

/**
 * `shares` with each one wide enough to see beside the gaps. They still add up
 * to 1, and a share of zero stays zero.
 */
export function visibleShares(shares: readonly number[]): number[] {
  const floor = Math.min(0.015, 0.1 / shares.length);
  const raised = shares.map((share) => (share === 0 ? 0 : Math.max(share, floor)));
  const sum = raised.reduce((total, share) => total + share, 0);
  return raised.map((share) => share / sum);
}

/** One segment per share, left to right over a bar from 0 to 100. */
export function splitSegments(shares: readonly number[]): { x: number; width: number }[] {
  let x = 0;
  return shares.map((share) => {
    const segment = { x, width: share * 100 };
    x += segment.width;
    return segment;
  });
}

const RADIUS = 24;
const CENTRE = { x: 50, y: 30 };

/** The point on the pie's edge that is `turn` of the way clockwise from the top. */
function rim(turn: number): string {
  const angle = turn * 2 * Math.PI;
  const x = CENTRE.x + RADIUS * Math.sin(angle);
  const y = CENTRE.y - RADIUS * Math.cos(angle);
  return `${x.toFixed(3)},${y.toFixed(3)}`;
}

/**
 * One SVG path per share, clockwise from twelve o'clock. A share of zero has an
 * empty path.
 */
export function pieSlices(shares: readonly number[]): string[] {
  let start = 0;
  return shares.map((share) => {
    const [from, middle, to] = [start, start + share / 2, start + share];
    start = to;
    if (share === 0) return '';
    // Two arcs, because one cannot end where it starts.
    const arcs = [middle, to].map((turn) => `A${RADIUS},${RADIUS} 0 0 1 ${rim(turn)}`).join(' ');
    return share === 1
      ? `M${rim(from)} ${arcs} Z`
      : `M${CENTRE.x},${CENTRE.y} L${rim(from)} ${arcs} Z`;
  });
}

// MARK: Labels

/** The characters a label under the axis has room for. A date fits. */
const LABEL_CHARS = 10;
/** The widest a character of a label gets, and the space between two labels, in px. */
const CHAR_PX = 7;
const LABEL_GAP_PX = 4;

/**
 * How many positions each label under the axis spans, so that the labels never
 * overlap. At 1, every position has its label.
 */
export function labelStep({
  count,
  width,
  longest,
}: {
  count: number;
  /** The width of the plot in px, or 0 before it is measured. */
  width: number;
  /** The length of the longest label in characters. */
  longest: number;
}): number {
  const needed = Math.min(longest, LABEL_CHARS) * CHAR_PX + LABEL_GAP_PX;
  return Math.min(Math.ceil((needed * count) / width), count);
}
