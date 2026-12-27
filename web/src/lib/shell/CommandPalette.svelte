<script lang="ts">
import { usePalette } from '#lib/stores/palette.svelte.ts';
import PaletteDialog from './PaletteDialog.svelte';

/** The command palette, which ⌘K and Ctrl+K open blank or close. */
const palette = usePalette();

function onkeydown(event: KeyboardEvent) {
  if (event.key !== 'k' || !(event.metaKey || event.ctrlKey)) return;
  event.preventDefault();
  if (palette.edit === null) palette.openBlank();
  else palette.close();
}
</script>

<svelte:window {onkeydown} />

{#key palette.edit}
  {#if palette.edit !== null}
    <PaletteDialog edit={palette.edit} onclose={() => palette.close()} />
  {/if}
{/key}
