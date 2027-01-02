<script lang="ts">
import type { Snippet } from 'svelte';

interface Props {
  /** What a screen reader calls the content. */
  label: string;
  children: Snippet;
}

/**
 * Scrolls wide content sideways in place of the whole page. It takes the focus
 * while there is anything to scroll, so that the arrow keys can scroll it.
 */
const { label, children }: Props = $props();

let room = $state(0);
let width = $state(0);
const region = $derived(
  width > room ? ({ role: 'region', tabindex: 0, 'aria-label': label } as const) : {},
);
</script>

<div class="scroller" bind:clientWidth={room} {...region}>
  <div class="content" bind:offsetWidth={width}>{@render children()}</div>
</div>

<style lang="scss">
@use 'mixins/focus';

.scroller {
  overflow-x: auto;
  contain: inline-size;

  &:focus-visible { @include focus.focus-ring(-2px); }
}

.content {
  width: fit-content;
  min-width: 100%;
}
</style>
