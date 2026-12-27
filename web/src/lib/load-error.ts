import type { ApiError } from '#lib/api/generated/contract.ts';
import { queryFailure } from '#lib/wasm.ts';

/**
 * What to tell the user about a failed load. A refused filter quotes the text
 * of `query` at fault; any other failure follows `prefix`.
 */
export function loadErrorText(prefix: string, { error, message }: ApiError, query: string): string {
  return error.kind === 'query' ? queryFailure(query, error.detail) : `${prefix}: ${message}`;
}
