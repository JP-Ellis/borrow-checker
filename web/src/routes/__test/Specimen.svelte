<script lang="ts">
import type { Snippet } from 'svelte';

/** One captioned example on a component's QA page. */
const { caption, children }: { caption: string; children: Snippet } = $props();
</script>

<section>
  <p>{caption}</p>
  {@render children()}
</section>

<style lang="scss">
p {
  font-size: 11px;
  color: var(--bc-ink-mute);
  margin-bottom: 8px;
}
</style>
