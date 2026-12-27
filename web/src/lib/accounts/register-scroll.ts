/** Holds the scroll position of the accounts page while its rows change. */

/** A row, and its place in the scrolling column. */
export interface ScrollAnchor {
  id: string;
  /** The pixels from the column's top edge to the row's. */
  offset: number;
}

/** The first row in view, or `null` when none is. */
export function captureAnchor(scroller: HTMLElement): ScrollAnchor | null {
  const { top } = scroller.getBoundingClientRect();
  for (const row of scroller.querySelectorAll<HTMLElement>('[data-tx-id]')) {
    const box = row.getBoundingClientRect();
    const id = row.dataset.txId;
    if (box.bottom > top && id !== undefined) return { id, offset: box.top - top };
  }
  return null;
}

/** Scrolls the anchor's row back to its place. A row that has gone moves nothing. */
export function restoreAnchor(scroller: HTMLElement, { id, offset }: ScrollAnchor): void {
  const row = rowOf(scroller, id);
  if (row === null) return;
  const { top } = scroller.getBoundingClientRect();
  scroller.scrollTop += Math.round(row.getBoundingClientRect().top - top - offset);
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
