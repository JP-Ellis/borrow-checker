/** How an open editor answers a new copy of its transaction. */
import type { Transaction } from '#lib/api/generated/contract.ts';
import { baseOf, contentKey } from './draft.ts';

export type CopyOrigin =
  /** It has another transaction's id. */
  | 'other'
  /** The editor has based itself on this very copy. */
  | 'known'
  /** It is the editor's base, but for names such as a tag's path. */
  | 'renamed'
  /** Someone changed the transaction. */
  | 'foreign';

export type CopyAnswer =
  | 'ignore'
  /** Replace the draft with it. */
  | 'adopt'
  /** Keep the draft, whose base is out of date. */
  | 'mark_stale';

/** A save owns the draft until it settles, so a copy that arrives meanwhile waits. */
export function answerCopy(saving: boolean, origin: CopyOrigin, dirty: boolean): CopyAnswer {
  if (saving || origin === 'other' || origin === 'known') return 'ignore';
  if (!dirty) return 'adopt';
  // A save names accounts and tags by id, so new names do not make it stale.
  return origin === 'renamed' ? 'ignore' : 'mark_stale';
}

/**
 * The copies that an editor has based itself on. A transaction has no version,
 * so the editor knows its own saves by their content. An older copy stays
 * known, because a list that loaded before a save can still arrive after it.
 */
export class KnownCopies {
  readonly #id: string;
  readonly #copies: Set<string>;
  #latest: string;

  constructor(first: Transaction) {
    this.#id = first.id;
    this.#copies = new Set([JSON.stringify(first)]);
    this.#latest = copyKey(first);
  }

  /** Records the copy that the editor is now based on. */
  record(copy: Transaction): void {
    this.#copies.add(JSON.stringify(copy));
    this.#latest = copyKey(copy);
  }

  origin(copy: Transaction): CopyOrigin {
    if (copy.id !== this.#id) return 'other';
    if (this.#copies.has(JSON.stringify(copy))) return 'known';
    return copyKey(copy) === this.#latest ? 'renamed' : 'foreign';
  }
}

/** Everything about a copy but the names in it. */
function copyKey(copy: Transaction): string {
  const flags = [copy, ...copy.postings].map(({ metadata }) =>
    metadata.map(({ mismatched }) => mismatched),
  );
  return JSON.stringify([
    contentKey(baseOf(copy)),
    copy.reconciliation,
    copy.postings.map(({ id }) => id),
    flags,
  ]);
}
