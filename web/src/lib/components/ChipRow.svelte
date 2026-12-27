<script lang="ts">
import type { Snippet } from 'svelte';

const { children, testid }: { children: Snippet; testid?: string } = $props();
</script>

<div class="row" data-testid={testid}>{@render children()}</div>

<style lang="scss">
.row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-2);
}
</style>
