<script lang="ts">
import ToastHost from '#lib/components/ToastHost.svelte';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';

const toasts = provideToasts(new ToastStore());
const view = { label: 'View', onActivate: () => {} };
</script>

<div class="showcase">
  <button type="button" onclick={() => toasts.push('info', 'Informational message.')}>
    Push info
  </button>
  <button type="button" onclick={() => toasts.push('success', 'Saved successfully.')}>
    Push success
  </button>
  <button type="button" onclick={() => toasts.push('error', 'Something went wrong.')}>
    Push error
  </button>
  <button
    type="button"
    onclick={() =>
      toasts.push(
        'warn',
        'Transaction saved on 2026-06-01 — outside the current view (January 2025).',
        view,
      )}
  >
    Push warn + action
  </button>
  <button
    type="button"
    onclick={() =>
      toasts.pushSticky(
        'warn',
        'Saved with 2 warnings:\nTransaction does not balance.\nAccount Expenses:Food is closed.',
        view,
      )}
  >
    Push sticky warn
  </button>
</div>
<ToastHost />

<style lang="scss">
.showcase {
  padding: 24px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  max-width: 480px;
}
</style>
