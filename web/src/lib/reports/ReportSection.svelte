<script lang="ts">
import { type Snippet, untrack } from 'svelte';
import type { ReportSection } from '#lib/api/generated/contract.ts';

interface Props {
  section: ReportSection;
  /** Whether the section is unfolded. It starts as `section.collapsed` says. */
  open?: boolean;
  /** The section's blocks. */
  children: Snippet;
}

/** A run of blocks. One with a title folds. */
// Untracked, or a refresh that changes `collapsed` would undo the reader's folding.
let { section, open = $bindable(untrack(() => !section.collapsed)), children }: Props = $props();
</script>

{#if section.title === null}
  <div class="blocks">{@render children()}</div>
{:else}
  <details bind:open>
    <summary><h2>{section.title}</h2></summary>
    <div class="blocks">{@render children()}</div>
  </details>
{/if}

<style lang="scss">
@use 'mixins/focus';

summary {
  width: fit-content;
  max-width: 100%;
  margin-block-end: var(--bc-space-3);
  color: var(--bc-ink-mute);
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring; }
}

h2 {
  display: inline;
  font-size: var(--bc-text-section);
  font-weight: 600;
  color: var(--bc-ink);
  overflow-wrap: anywhere;
}

.blocks {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-6);
}
</style>
