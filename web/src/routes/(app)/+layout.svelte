<script lang="ts">
import type { Snippet } from 'svelte';
import Shell from '#lib/shell/Shell.svelte';
import { loadSettings } from '#lib/stores/settings.svelte.ts';

const { children }: { children: Snippet } = $props();

const settings = loadSettings();
</script>

<!-- Nothing renders before the settings settle: the shell rewrites and stores
     the URL, which depends on the financial year's first day. -->
{#await settings then { info, loadError }}
  <Shell settings={info} {loadError}>{@render children()}</Shell>
{/await}
