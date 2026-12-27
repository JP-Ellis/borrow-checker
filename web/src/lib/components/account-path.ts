/** An account path such as `Assets :: Bank :: Savings`, searched and split for display. */
import type { AccountNode, AccountRef } from '#lib/api/generated/contract.ts';

/**
 * Each account named by its full path, in the order given. A path starts at the
 * first account whose parent is not in `nodes`.
 */
export function accountPaths(nodes: readonly AccountNode[]): AccountRef[] {
  const byId = new Map(nodes.map((node) => [node.id, node]));
  return nodes.map((node) => {
    const names: string[] = [];
    const seen = new Set<string>();
    let current: AccountNode | undefined = node;
    while (current !== undefined && !seen.has(current.id)) {
      seen.add(current.id);
      names.unshift(current.name);
      current = current.parent_id === null ? undefined : byId.get(current.parent_id);
    }
    return { id: node.id, name: names.join(' :: ') };
  });
}

/** The accounts whose path contains `query` in any case, in the order given. */
export function filterAccounts(accounts: readonly AccountRef[], query: string): AccountRef[] {
  const wanted = query.trim().toLowerCase();
  return accounts.filter(({ name }) => name.toLowerCase().includes(wanted));
}

/** Text parted around the piece a search found; `hit` is empty when it found none. */
export interface Marked {
  before: string;
  hit: string;
  after: string;
}

/**
 * `path` cut after its last separator, `::` or `:`, with the first occurrence
 * of `query` marked. An occurrence that spans the cut is marked on both sides.
 */
export function markPath(path: string, query: string): { prefix: Marked; leaf: Marked } {
  const spaced = path.lastIndexOf(' :: ');
  const cut = spaced === -1 ? path.lastIndexOf(':') + 1 : spaced + ' :: '.length;
  const [start, end] = findIgnoringCase(path, query.trim());

  const part = (from: number, to: number): Marked => {
    const within = (at: number) => Math.min(Math.max(at, from), to);
    return {
      before: path.slice(from, within(start)),
      hit: path.slice(within(start), within(end)),
      after: path.slice(within(end), to),
    };
  };
  return { prefix: part(0, cut), leaf: part(cut, path.length) };
}

/** Where `query` first occurs in `text`, or an empty range past the end. */
function findIgnoringCase(text: string, query: string): [start: number, end: number] {
  const nowhere: [number, number] = [text.length, text.length];
  const wanted = query.toLowerCase();
  if (wanted === '') return nowhere;
  const from = text.toLowerCase().indexOf(wanted);
  if (from === -1) return nowhere;
  const to = from + wanted.length;

  // Lowercasing can lengthen a character (`İ`), so walk both texts together to
  // find the whole characters the occurrence touches.
  let start = 0;
  let original = 0;
  let lowered = 0;
  for (const char of text) {
    if (lowered >= to) break;
    if (lowered <= from) start = original;
    original += char.length;
    lowered += char.toLowerCase().length;
  }
  return [start, original];
}
