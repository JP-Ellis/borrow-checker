import { expect, onTestFinished, test } from 'vitest';
import { captureAnchors, restoreAnchor } from './register-scroll.ts';

/** A 100 px column over 50 px rows with these ids. */
function column(ids: readonly string[]) {
  const scroller = document.createElement('div');
  // The browser's own anchoring would hide a missing restore.
  scroller.style.cssText = 'height: 100px; overflow-y: scroll; overflow-anchor: none';
  const show = (rows: readonly string[]) =>
    scroller.replaceChildren(
      ...rows.map((id) => {
        const row = document.createElement('div');
        row.dataset.txId = id;
        row.style.height = '50px';
        return row;
      }),
    );
  show(ids);
  document.body.append(scroller);
  onTestFinished(() => scroller.remove());
  return { scroller, show };
}

// `b` starts 10 px above the top edge, and `c`, which is open, 40 px below it.
test.each<[string, after: string[], scrollTop: number]>([
  ['the open row where it was, though it moved', ['c', 'a', 'b', 'd', 'e', 'f'], 0],
  ['the open row, below rows that arrived', ['new', 'a', 'b', 'c', 'd', 'e', 'f'], 110],
  ['the first row in view, once the open row is gone', ['new', 'a', 'b', 'd', 'e', 'f'], 110],
  ['the position, with neither left', ['a', 'd', 'e', 'f', 'g', 'h'], 60],
])('a reload holds %s', (_, after, scrollTop) => {
  const { scroller, show } = column(['a', 'b', 'c', 'd', 'e', 'f']);
  scroller.scrollTop = 60;
  const anchors = captureAnchors(scroller, 'c');
  show(after);
  restoreAnchor(scroller, anchors);
  expect(scroller.scrollTop).toBe(scrollTop);
});
