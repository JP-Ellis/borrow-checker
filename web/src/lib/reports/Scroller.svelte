<script lang="ts">
import type { Snippet } from 'svelte';

interface Props {
  /** What a screen reader calls the content. */
  label: string;
  children: Snippet;
}

/**
 * Scrolls wide content sideways in place of the whole page. It takes the focus
 * while there is anything to scroll, so that the arrow keys can scroll it. A
 * shadow lies on each edge that hides more of it.
 */
const { label, children }: Props = $props();

let room = $state(0);
let width = $state(0);
/** How far the content is scrolled. */
let offset = $state(0);
const region = $derived(
  width > room ? ({ role: 'region', tabindex: 0, 'aria-label': label } as const) : {},
);
</script>

<!-- A scroll can end within a pixel of the edge. -->
<div class={['frame', { more_before: offset > 1, more_after: width - room - offset > 1 }]}>
  <div
    class="scroller"
    bind:clientWidth={room}
    onscroll={({ currentTarget }) => (offset = currentTarget.scrollLeft)}
    {...region}
  >
    <div class="content" bind:offsetWidth={width}>{@render children()}</div>
  </div>
</div>

<style lang="scss">
@use 'mixins/focus';

.frame {
  position: relative;
  min-width: 0;

  &::before,
  &::after {
    content: '';
    position: absolute;
    inset-block: 0;
    z-index: 1;
    width: var(--bc-space-7);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--bc-duration-fast) var(--bc-ease-out);
  }

  /* Ink, because black does not show on the dark theme. */
  &::before {
    left: 0;
    background: linear-gradient(
      to right,
      color-mix(in srgb, var(--bc-ink) 28%, transparent),
      transparent
    );
  }

  &::after {
    right: 0;
    background: linear-gradient(
      to left,
      color-mix(in srgb, var(--bc-ink) 28%, transparent),
      transparent
    );
  }
}

.more_before::before,
.more_after::after { opacity: 1; }

.scroller {
  overflow-x: auto;
  container-type: inline-size;

  &:focus-visible { @include focus.focus-ring(-2px); }
}

.content {
  width: fit-content;
  min-width: 100%;
}
</style>
