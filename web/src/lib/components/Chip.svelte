<script lang="ts">
import type { Snippet } from 'svelte';

interface Props {
  children: Snippet;
  /** `bare` has no skin of its own, for a chip inside a container that has one. */
  variant?: 'outlined' | 'filled' | 'bare' | 'accent';
  /** Adds the `×` button, which `label` names. */
  remove?: { label: string; run: () => void };
  /** Hover text. */
  title?: string | null;
}

const { children, variant = 'outlined', remove, title }: Props = $props();
</script>

<span class={['chip', variant]} {title}>
  {@render children()}
  {#if remove}
    <button class="remove" type="button" aria-label={remove.label} onclick={remove.run}>×</button>
  {/if}
</span>

<style lang="scss">
@use 'mixins/focus';

.chip {
  display: inline-flex;
  align-items: center;
  gap: var(--bc-space-1);
}

/* MARK: Variants */
/* The three skinned variants share one silhouette — a 6px-radius, sans-serif
   token with uniform padding — and differ only in fill and colour. This keeps
   the chip family visually distinct from the fully-round status pill and the
   near-square tag token. `white-space: nowrap` keeps multi-word labels
   ("account: 3 selected", "1 Jul 2026 ⤳ 30 Sep 2026") from wrapping mid-chip. */
.outlined {
  padding: var(--bc-space-1) var(--bc-space-2);
  border-radius: var(--bc-radius-control);
  font-size: var(--bc-text-caption);
  white-space: nowrap;
  background: var(--bc-surface-alt);
  border: 1px solid var(--bc-border);
  color: var(--bc-ink);
}

.filled {
  padding: var(--bc-space-1) var(--bc-space-2);
  border-radius: var(--bc-radius-control);
  font-size: var(--bc-text-caption);
  white-space: nowrap;
  background: var(--bc-surface-accent);
  color: var(--bc-ink-soft);
}

.accent {
  padding: var(--bc-space-1) var(--bc-space-2);
  border-radius: var(--bc-radius-control);
  font-size: var(--bc-text-caption);
  white-space: nowrap;
  background: var(--bc-accent-soft);
  border: 1px solid color-mix(in oklch, var(--bc-accent) 30%, var(--bc-border));
  color: var(--bc-accent);
  /* Only interactive chips use this skin, so the whole chip signals it. */
  cursor: pointer;
}

/* MARK: Remove button */
.remove {
  border: none;
  background: transparent;
  cursor: pointer;
  color: var(--bc-ink-mute);
  line-height: 1;
  padding: 0 var(--bc-space-1);
  font-size: var(--bc-text-caption);

  &:hover { color: var(--bc-bad); }
  &:focus-visible { @include focus.focus-ring(2px); }
}
</style>
