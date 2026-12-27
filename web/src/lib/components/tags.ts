import type { TagInfo } from '#lib/api/generated/contract.ts';

/**
 * The tags whose path contains `query` in any case, less the `chosen` ones. A
 * chosen tag is known by its id, since its path can be from before a rename.
 */
export function filterTags(
  known: readonly TagInfo[],
  query: string,
  chosen: readonly TagInfo[],
): TagInfo[] {
  const wanted = query.trim().toLowerCase();
  const taken = new Set(chosen.map(({ id }) => id));
  return known.filter(({ id, path }) => !taken.has(id) && path.toLowerCase().includes(wanted));
}

/** The path a new tag typed as `query` would take, or `null` for a blank or known one. */
export function newTagPath(known: readonly TagInfo[], query: string): string | null {
  const path = query.trim();
  return path === '' || known.some((tag) => tag.path === path) ? null : path;
}
