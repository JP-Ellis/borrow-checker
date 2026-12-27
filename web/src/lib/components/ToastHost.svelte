<script lang="ts">
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import Toast from './Toast.svelte';

const toasts = useToasts();

/** Puts the stack in the top layer, above every overlay open before it. */
function promote(host: HTMLElement) {
  host.showPopover();
}
</script>

<div class="host" popover="manual" role="status" aria-live="polite" {@attach promote}>
  {#each toasts.items as toast (toast.id)}
    <Toast {toast} ondismiss={() => toasts.dismiss(toast.id)} />
  {/each}
</div>

<style lang="scss">
.host {
  /* Reset UA popover styles */
  margin: 0;
  padding: 0;
  border: none;
  background: transparent;

  /* Bottom-right stack; newest toast nearest the corner */
  position: fixed;
  inset: auto var(--bc-space-4) var(--bc-space-4) auto;
  display: flex;
  flex-direction: column-reverse;
  gap: var(--bc-space-2);
  width: min(360px, calc(100vw - var(--bc-space-6)));

  /* Empty container must not swallow clicks; cards re-enable pointer events */
  pointer-events: none;
}
</style>
