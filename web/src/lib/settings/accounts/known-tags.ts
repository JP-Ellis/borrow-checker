import type { TagInfo } from '#lib/api/generated/contract.ts';

/** The tags that every row's picker offers. */
export interface KnownTags {
  /** One entry per id. */
  readonly list: readonly TagInfo[];
  /** Adds a tag the user just created. */
  add: (tag: TagInfo) => void;
}
