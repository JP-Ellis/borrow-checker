/** The register's Category column: a transaction's other accounts as one label. */

/** Stands for accounts that share no root. */
export const SPLIT_LABEL = 'split transaction';

const SEPARATOR = ' :: ';

type Path = readonly string[];

/**
 * One account's own path, several folded like a shell expansion, such as
 * `Expenses :: {Groceries, Healthcare}`, or a dash for none.
 */
export function categoryLabel(accounts: readonly string[]): string {
  if (accounts.length === 0) return '—';
  return fold(accounts.map((account) => account.split(SEPARATOR))) ?? SPLIT_LABEL;
}

/** `paths` with their common start written once, or `null` when they have none. */
function fold(paths: readonly Path[]): string | null {
  const [first = [], ...others] = paths;
  if (others.length === 0) return first.join(SEPARATOR);

  let shared = first.findIndex((name, i) => others.some((path) => path[i] !== name));
  if (shared === -1) shared = first.length;
  if (shared === 0) return null;

  const short = paths.filter((path) => path.length === shared).length;
  if (short === paths.length) return first.join(SEPARATOR);
  if (short > 0) {
    // One account contains another. A step back lists both as siblings.
    const above = shared - 1;
    if (above === 0) return null;
    return braced(
      first.slice(0, above),
      paths.map((path) => path.slice(above).join(SEPARATOR)),
    );
  }

  const branches = Map.groupBy(
    paths.map((path) => path.slice(shared)),
    ([head]) => head,
  );
  return braced(
    first.slice(0, shared),
    [...branches.values()].map(
      (tails) => fold(tails) ?? tails.map((tail) => tail.join(SEPARATOR)).join(', '),
    ),
  );
}

function braced(prefix: Path, parts: readonly string[]): string {
  const inner = parts.length === 1 ? parts.join('') : `{${parts.join(', ')}}`;
  return [...prefix, inner].join(SEPARATOR);
}
