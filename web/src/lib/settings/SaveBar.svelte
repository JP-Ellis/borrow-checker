<script lang="ts">
import type { Snippet } from 'svelte';

interface Props {
  /** What it saves, which prefixes its test ids. */
  name: string;
  /** Whether there is anything to save. */
  open: boolean;
  /** The words on Save. */
  label?: string;
  saving: boolean;
  /** Whether something other than a running save stops Save. */
  blocked?: boolean;
  onsave: () => void;
  ondiscard: () => void;
  /** What Save would write, and what stops it. */
  children?: Snippet;
}

/** Saves or discards the staged edits of a settings section. */
const {
  name,
  open,
  label = 'save',
  saving,
  blocked = false,
  onsave,
  ondiscard,
  children,
}: Props = $props();
</script>

<div class={['savebar', { open }]} data-testid={`${name}-savebar`}>
  {@render children?.()}
  <span class="spacer"></span>
  <button type="button" data-testid={`${name}-discard`} disabled={saving} onclick={ondiscard}>
    discard
  </button>
  <button
    class="primary"
    type="button"
    data-testid={`${name}-save`}
    disabled={saving || blocked}
    onclick={onsave}
  >
    {label}
  </button>
</div>

<style lang="scss">
@use 'settings';

.savebar {
  position: sticky;
  top: 0;
  z-index: var(--bc-z-raised);
  display: none;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-2) var(--bc-space-4);
  padding: var(--bc-space-2) var(--bc-space-5);
  background: var(--bc-surface);
  border-bottom: 2px solid var(--bc-border-strong);

  &.open { display: flex; }
}

.spacer { flex: 1; }

button { @include settings.button; }

.primary {
  background: var(--bc-accent);
  border-color: var(--bc-accent);
  color: var(--bc-bg);
}
</style>
