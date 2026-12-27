import { expect, test } from 'vitest';
import type { IsoDate } from '#lib/api/generated/contract.ts';
import { metaText } from './meta-text.ts';

test.each<[string[], IsoDate | null, IsoDate | null, string]>([
  [['AUD', 'USD'], '2026-01-05', '2026-10-31', 'AUD · opened 2026-01-05 · closed 2026-10-31'],
  [[], null, null, ''],
  [[], null, '2026-10-31', 'closed 2026-10-31'],
])('of %j, opened %s, closed %s', (commodity_codes, opened_on, closed_on, expected) => {
  expect(metaText({ commodity_codes, opened_on, closed_on })).toBe(expected);
});
