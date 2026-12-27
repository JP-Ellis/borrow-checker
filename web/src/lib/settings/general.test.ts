import { expect, it } from 'vitest';
import { financialYearStart } from './general.ts';

it.each([
  [1, 1, '1st January'],
  [12, 2, '2nd December'],
  [7, 3, '3rd July'],
  [7, 4, '4th July'],
  [7, 11, '11th July'],
  [7, 12, '12th July'],
  [7, 13, '13th July'],
  [7, 21, '21st July'],
  [7, 22, '22nd July'],
  [7, 23, '23rd July'],
  [7, 28, '28th July'],
  [0, 1, '1st Unknown'],
  [13, 1, '1st Unknown'],
])('month %i, day %i reads %s', (month, day, expected) => {
  expect(financialYearStart(month, day)).toBe(expected);
});
