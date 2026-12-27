import { expect, test } from 'vitest';
import { ApiError } from '#lib/api/generated/contract.ts';

test('an API error keeps its kind', () => {
  expect(new ApiError({ kind: 'signed_out' }).error.kind).toBe('signed_out');
});
