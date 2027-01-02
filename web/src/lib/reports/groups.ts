/** How a report's groups of transactions are named on the page. */
import type { ReportGroup, ReportItem } from '#lib/api/generated/contract.ts';

/** The id of a group's element, to scroll to. */
export function groupAnchor(key: string): string {
  return `report-group-${encodeURIComponent(key)}`;
}

/** The keys of the groups of a block that start open: a group that is alone. */
export function startsOpen(groups: readonly ReportGroup[]): string[] {
  const [first, second] = groups;
  return first === undefined || second !== undefined ? [] : [first.key];
}

/** A part of a report and a key that no other part beside it has. */
export interface Keyed<T> {
  key: string;
  item: T;
}

/**
 * Each of `items` keyed by its `name`, and by its place among the items that
 * share the name. An item keeps its key when others come and go around it.
 */
export function keyed<T>(items: readonly T[], name: (item: T) => unknown): Keyed<T>[] {
  const seen = new Map<string, number>();
  return items.map((item) => {
    const text = JSON.stringify(name(item));
    const nth = seen.get(text) ?? 0;
    seen.set(text, nth + 1);
    return { key: `${nth} ${text}`, item };
  });
}

/**
 * The rows of a group. A key holds the group and the transaction, so that an
 * open editor never passes to another one when a new run of the report moves
 * the items.
 */
export function itemRows({ key, items }: ReportGroup): Keyed<ReportItem>[] {
  return keyed(items, ({ transaction }) => [key, transaction.id]);
}
