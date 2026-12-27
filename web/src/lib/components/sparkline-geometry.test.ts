import { expect, test } from 'vitest';
import type { DecimalString } from '#lib/api/generated/contract.ts';
import { areaPoints, heights, plot } from './sparkline-geometry.ts';

test.each<[string, string[][], number[][]]>([
  ['the least at the bottom and the greatest at the top', [['0', '100']], [[0, 1]]],
  ['a series that starts above zero', [['50', '75', '100']], [[0, 0.5, 1]]],
  ['equal values halfway', [['50', '50']], [[0.5, 0.5]]],
  ['only zeros halfway', [['0', '0.00']], [[0.5, 0.5]]],
  ['two series on one scale', [['100'], ['60', '0']], [[1], [0.6, 0]]],
  ['equal series halfway', [['50'], ['50.00']], [[0.5], [0.5]]],
  ['nothing', [[], []], [[], []]],
])('heights puts %s', (_, series, expected) => {
  expect(heights(...(series as DecimalString[][]))).toEqual(expected);
});

test.each<[string, number[], number[][]]>([
  [
    'the ends at the edges',
    [0, 0.5, 1],
    [
      [0, 40],
      [50, 20],
      [100, 0],
    ],
  ],
  ['a lone point in the middle', [1], [[50, 0]]],
])('plot puts %s', (_, input, expected) => {
  const points = plot(input, { width: 100, top: 0, bottom: 40 });
  expect(points.map(({ x, y }) => [x, y])).toEqual(expected);
});

test.each([
  [
    'closes along the bottom',
    [
      { x: 0, y: 10 },
      { x: 100, y: 20 },
    ],
    '0.00,10.00 100.00,20.00 100.00,52.00 0.00,52.00',
  ],
  ['is empty without points', [], ''],
])('the area %s', (_, points, expected) => {
  expect(areaPoints(points, 52)).toBe(expected);
});
