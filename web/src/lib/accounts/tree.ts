/** The account list as the hierarchy the sidebar shows. */
import type { AccountNode, AccountType } from '#lib/api/generated/contract.ts';

export interface AccountBranch {
  node: AccountNode;
  /** The full path, such as `Assets :: Bank :: Savings`. */
  path: string;
  /** Sorted by name. */
  children: readonly AccountBranch[];
}

/** The order of the top level. */
const TYPE_RANK: Record<AccountType, number> = {
  Asset: 0,
  Liability: 1,
  Equity: 2,
  Income: 3,
  Expense: 4,
};

function byName(a: AccountNode, b: AccountNode): number {
  if (a.name === b.name) return 0;
  return a.name < b.name ? -1 : 1;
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

  return (byParent.get(null) ?? [])
    .toSorted((a, b) => TYPE_RANK[a.account_type] - TYPE_RANK[b.account_type] || byName(a, b))
    .map((node) => branch(node, ''));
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
