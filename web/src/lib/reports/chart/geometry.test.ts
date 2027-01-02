import { expect, test } from 'vitest';
import type { ChartScale } from '#lib/wasm.ts';
import {
  areaPoints,
  barRects,
  labelStep,
  lineDash,
  linePoints,
  pieSlices,
  splitSegments,
} from './geometry.ts';

/** A scale with only what the geometry reads: `[from, to]` per point per series. */
function scale(zero: number, ...series: [from: number, to: number][][]): ChartScale {
  const spans = series.map((points) => points.map(([from, to]) => ({ from, to })));
  return { zero, spans } as unknown as ChartScale;
}

test('split segments tile the bar', () => {
  expect(splitSegments([0.25, 0.75])).toEqual([
    { x: 0, width: 25 },
    { x: 25, width: 75 },
  ]);
});

test('bars below zero hang from the zero line', () => {
  expect(barRects(scale(0.25, [[0.25, 0]]), false)).toMatchObject([{ y: 40, height: 12 }]);
});

test('grouped bars share a position without overlapping', () => {
  const both: [number, number][] = [
    [0, 1],
    [0, 0.5],
  ];
  const rects = barRects(scale(0, both, both), false);
  const edges = rects
    .filter(({ point }) => point === 0)
    .map(({ x, width }) => [x, x + width] as const);
  expect(edges).toEqual([
    [5, 25],
    [25, 45],
  ]);
});

test('stacked bars share a column, each parted from the one nearer zero', () => {
  const stack = scale(
    0.5,
    [
      [0.5, 0.75],
      [0.5, 0.25],
    ],
    [
      [0.75, 1],
      [0.25, 0],
    ],
  );
  expect(barRects(stack, true)).toMatchObject([
    { x: 5, width: 40, y: 16, height: 12 },
    { x: 55, width: 40, y: 28, height: 12 },
    { x: 5, width: 40, y: 4, height: 12 - 2 / 3 },
    { x: 55, width: 40, y: 40 + 2 / 3, height: 12 - 2 / 3 },
  ]);
});

test('a thin stacked segment keeps half its height', () => {
  const [, thin] = barRects(scale(0, [[0, 0.5]], [[0.5, 0.51]], [[0.51, 1]]), true);
  expect(thin?.y).toBeCloseTo(27.52);
  expect(thin?.height).toBeCloseTo(0.24);
});

test.each([[[1]], [[1, 0]]])('the only slice of %j is a full circle', (shares) => {
  const [circle, ...rest] = pieSlices(shares);
  expect(rest.join('')).toBe('');
  expect(circle?.match(/A/g)).toHaveLength(2);
  expect(circle).not.toContain('NaN');
});

test('slices run clockwise from twelve o’clock', () => {
  expect(pieSlices([0.25, 0.75])).toEqual([
    'M50,30 L50.000,6.000 A24,24 0 0 1 66.971,13.029 A24,24 0 0 1 74.000,30.000 Z',
    'M50,30 L74.000,30.000 A24,24 0 0 1 33.029,46.971 A24,24 0 0 1 50.000,6.000 Z',
  ]);
});

test('a single point still makes a line', () => {
  expect(linePoints([{ to: 1 }])).toBe('0.00,4.00 100.00,4.00');
});

test('an area closes on the zero line', () => {
  expect(areaPoints([{ to: 1 }, { to: 0 }], 0.5)).toBe(
    '25.00,4.00 75.00,52.00 75.00,28.00 25.00,28.00',
  );
});

test('the first seven lines differ in their dashes', () => {
  expect(new Set(Array.from({ length: 7 }, (_, i) => lineDash(i))).size).toBe(7);
});

test.each([
  ['every label, when they fit', { count: 12, width: 1200, longest: 7 }, 1],
  ['some labels, on a phone', { count: 12, width: 280, longest: 7 }, 3],
  ['some labels, for a long history', { count: 400, width: 1200, longest: 10 }, 25],
  ['one label, when nothing else fits', { count: 2, width: 20, longest: 10 }, 2],
  ['a long word, as its first characters', { count: 3, width: 300, longest: 60 }, 1],
  ['one label, before the chart is measured', { count: 12, width: 0, longest: 7 }, 12],
])('the axis shows %s', (_, axis, step) => {
  expect(labelStep(axis)).toBe(step);
});
