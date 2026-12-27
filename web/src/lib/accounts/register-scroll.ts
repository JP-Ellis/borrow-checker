/** Holds the scroll position of the accounts page while its rows change. */

/** A row, and its place in the scrolling column. */
export interface ScrollAnchor {
  id: string;
  /** The pixels from the column's top edge to the row's. */
  offset: number;
}

/**
 * The rows to hold still, best first: the open one when it or its editor is in
 * view, so a save that re-sorts it keeps it there, then the first row in view.
 */
export function captureAnchors(scroller: HTMLElement, open: string | null): ScrollAnchor[] {
  const view = scroller.getBoundingClientRect();
  const anchor = (row: HTMLElement, id: string): ScrollAnchor => ({
    id,
    offset: row.getBoundingClientRect().top - view.top,
  });
  const anchors: ScrollAnchor[] = [];
  const opened = open === null ? null : rowOf(scroller, open);
  if (open !== null && opened !== null) {
    const { bottom } = (opened.nextElementSibling ?? opened).getBoundingClientRect();
    if (bottom > view.top && opened.getBoundingClientRect().top < view.bottom) {
      anchors.push(anchor(opened, open));
    }
  }
  for (const row of scroller.querySelectorAll<HTMLElement>('[data-tx-id]')) {
    const id = row.dataset.txId;
    if (row.getBoundingClientRect().bottom > view.top && id !== undefined) {
      anchors.push(anchor(row, id));
      break;
    }
  }
  return anchors;
}

/** Scrolls the first anchor whose row is still there back to its place. */
export function restoreAnchor(scroller: HTMLElement, anchors: readonly ScrollAnchor[]): void {
  for (const { id, offset } of anchors) {
    const row = rowOf(scroller, id);
    if (row === null) continue;
    const { top } = scroller.getBoundingClientRect();
    scroller.scrollTop += Math.round(row.getBoundingClientRect().top - top - offset);
    return;
  }
}

/** Scrolls up to `register` when its top is out of view above. */
export function scrollUpTo(scroller: HTMLElement, register: HTMLElement): void {
  const offset = register.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
  if (offset < 0) scroller.scrollTop += Math.round(offset);
}

/** Scrolls the row of transaction `id` to the middle of the view. */
export function revealRow(container: HTMLElement, id: string): void {
  rowOf(container, id)?.scrollIntoView({ block: 'center' });
}

function rowOf(container: HTMLElement, id: string): HTMLElement | null {
  return container.querySelector(`[data-tx-id="${CSS.escape(id)}"]`);
}
