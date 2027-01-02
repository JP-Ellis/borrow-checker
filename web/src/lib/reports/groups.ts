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

/** An item and a key that no other row of the report has. */
export interface ItemRow {
  key: string;
  item: ReportItem;
}

/**
 * The rows of a group. A key holds the transaction, so that an open editor
 * never passes to another one when a new run of the report moves the items.
 */
export function itemRows({ key, items }: ReportGroup): ItemRow[] {
  const seen = new Map<string, number>();
  return items.map((item) => {
    const { id } = item.transaction;
    const nth = seen.get(id) ?? 0;
    seen.set(id, nth + 1);
    return { key: JSON.stringify([key, id, nth]), item };
  });
}
