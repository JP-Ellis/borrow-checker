<script lang="ts">
import type { Snippet } from 'svelte';

interface Props {
  children: Snippet;
  /** The options' list, which a combobox names in `aria-controls`. */
  listbox?: string;
  /** Grows with its longest row, for an input narrower than its options. */
  wide?: boolean;
}

/**
 * The drop-down of an input in a positioned container. A press on it leaves the
 * focus in the input, so a menu that closes on blur survives a drag of its own
 * scrollbar.
 */
const { children, listbox, wide = false }: Props = $props();

function keepFocus(event: MouseEvent) {
  // A `<select>` needs the press to open.
  if (!(event.target instanceof HTMLSelectElement)) event.preventDefault();
}
</script>

<!-- `tabindex` keeps a scrolling menu out of the tab order. -->
<ul
  id={listbox}
  class={['menu', wide && 'wide']}
  role={listbox === undefined ? 'presentation' : 'listbox'}
  tabindex="-1"
  onmousedown={keepFocus}
>
  {@render children()}
</ul>

<style lang="scss">
.menu {
  position: absolute;
  z-index: 20;
  inset-inline: 0;
  margin-block-start: var(--bc-space-1);
  max-height: 12rem;
  overflow-y: auto;
  list-style: none;
  padding: var(--bc-space-1);
  background: var(--bc-surface);
  border: 1px solid var(--bc-border-strong);
  border-radius: var(--bc-radius-card);
}

.wide {
  inset-inline-end: auto;
  min-width: 100%;
  width: max-content;
  max-width: min(28rem, 90vw);
}
</style>
