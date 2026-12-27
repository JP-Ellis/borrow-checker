import type { TagInfo } from '#lib/api/generated/contract.ts';

/**
 * The tags a budget's filter can choose from. A `selected` tag that `known`
 * lacks comes last, so the tags failing to load never drops the one stored.
 */
export function tagOptions(
  known: readonly TagInfo[],
  selected: TagInfo | null,
): readonly TagInfo[] {
  if (selected === null || known.some(({ id }) => id === selected.id)) return known;
  return [...known, selected];
}
