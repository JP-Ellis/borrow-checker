/** The account list as the hierarchy the sidebar shows. */
import type { AccountNode, AccountType } from '#lib/api/generated/contract.ts';

export interface AccountBranch {
  node: AccountNode;
  /** The full path, such as `Assets :: Bank :: Savings`. */
  path: string;
  /** Sorted by name. */
  children: readonly AccountBranch[];
}

/** Every type, in the order the top level shows them. */
export const ACCOUNT_TYPES: readonly AccountType[] = [
  'Asset',
  'Liability',
  'Equity',
  'Income',
  'Expense',
];

export function byName(a: { name: string }, b: { name: string }): number {
  if (a.name === b.name) return 0;
  return a.name < b.name ? -1 : 1;
}

type Ranked = Pick<AccountNode, 'name' | 'account_type'>;

/** The order of accounts at the top level. */
export function byTypeThenName(a: Ranked, b: Ranked): number {
  const rank = ({ account_type }: Ranked) => ACCOUNT_TYPES.indexOf(account_type);
  return rank(a) - rank(b) || byName(a, b);
}

/**
 * The top-level accounts by type, then name, each with everything below it. An
 * account that no root leads to is left out.
 */
export function accountTree(nodes: readonly AccountNode[]): AccountBranch[] {
  const byParent = Map.groupBy(nodes, (node) => node.parent_id);
  const branch = (node: AccountNode, prefix: string): AccountBranch => {
    const path = `${prefix}${node.name}`;
    return { node, path, children: below(node.id, `${path} :: `) };
  };
  const below = (parent: string, prefix: string) =>
    (byParent.get(parent) ?? []).toSorted(byName).map((node) => branch(node, prefix));

  return (byParent.get(null) ?? []).toSorted(byTypeThenName).map((node) => branch(node, ''));
}

/** Every branch of `tree`, each followed by those below it. */
export function flatten(tree: readonly AccountBranch[]): AccountBranch[] {
  return tree.flatMap((branch) => [branch, ...flatten(branch.children)]);
}

/** The ids above `id`, nearest first. A cycle ends the walk. */
export function ancestorsOf(nodes: readonly AccountNode[], id: string): string[] {
  const parents = new Map(nodes.map((node) => [node.id, node.parent_id]));
  const seen = new Set([id]);
  let parent = parents.get(id);
  while (parent != null && !seen.has(parent)) {
    seen.add(parent);
    parent = parents.get(parent);
  }
  return [...seen].slice(1);
}

/** The ids below `id`, at any depth. A cycle ends the walk. */
export function descendantsOf(nodes: readonly AccountNode[], id: string): string[] {
  const children = Map.groupBy(nodes, (node) => node.parent_id);
  // A `Set` also visits what is added while it is walked.
  const seen = new Set([id]);
  for (const parent of seen) {
    for (const child of children.get(parent) ?? []) seen.add(child.id);
  }
  return [...seen].slice(1);
}
