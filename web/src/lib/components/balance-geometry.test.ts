import { expect, test } from 'vitest';
import type { DecimalString } from '#lib/api/generated/contract.ts';
import { barGeometry } from './balance-geometry.ts';

test.each([
  ['a negative across zero', '-120', '-150', '100', 60, 12, 48],
  ['a positive across zero', '80', '-150', '100', 60, 60, 32],
  ['zero across zero', '0', '-100', '100', 50, 50, 0],
  ['an all-positive axis', '50', '0', '200', 0, 0, 25],
  ['an all-negative axis', '-50', '-200', '0', 100, 75, 25],
  ['a value above the axis', '300', '0', '200', 0, 0, 100],
  ['a value below the axis', '-300', '-100', '100', 50, 0, 50],
  ['an axis of no length', '0', '0', '0', 0, 0, 0],
])('barGeometry places %s', (_, value, lo, hi, zero, left, width) => {
  const bar = barGeometry(value as DecimalString, [lo as DecimalString, hi as DecimalString]);
  expect(bar.zero).toBeCloseTo(zero, 9);
  expect(bar.left).toBeCloseTo(left, 9);
  expect(bar.width).toBeCloseTo(width, 9);
});
