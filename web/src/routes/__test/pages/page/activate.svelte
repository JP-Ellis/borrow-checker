<script lang="ts">
import { ApiError, type DeviceRequest } from '#lib/api/generated/contract.ts';
import Activate from '#lib/auth/Activate.svelte';

const WAITING: Record<string, DeviceRequest> = {
  WDJBMJHT: { host: 'laptop', address: '192.0.2.5' },
  BCDFGHJK: {
    host: 'mediabackuprunner'.padEnd(64, '0123456789'),
    address: '2001:db8:85a3:8d3:1319:8a2e:370:7348',
  },
};

const server = {
  me: async () => ({ enabled: true, user: 'Sam' }),
  deviceRequest: async (code: string) => {
    const request = WAITING[code];
    if (request === undefined) {
      throw new ApiError({ kind: 'not_found', detail: 'no computer is waiting under this code' });
    }
    return request;
  },
  answerDevice: async () => undefined,
};

/** Approves the long-named computer, to show what follows an answer. */
function approve(frame: HTMLElement) {
  const field = frame.querySelector('input');
  if (field === null) return;
  field.value = 'BCDF-GHJK';
  field.dispatchEvent(new Event('input', { bubbles: true }));
  const watch = new MutationObserver(() => {
    // The button is disabled until the look-up has ended.
    const button = frame.querySelector<HTMLButtonElement>('.actions button:enabled');
    if (button === null) return;
    watch.disconnect();
    button.click();
  });
  watch.observe(frame, { attributes: true, childList: true, subtree: true });
  requestAnimationFrame(() => frame.querySelector('form')?.requestSubmit());
  return () => watch.disconnect();
}
</script>

<p class="note">
  <code>WDJB-MJHT</code> is a laptop, <code>BCDF-GHJK</code> has a long name, and any other code is
  unknown.
</p>
<Activate {server} />
<p class="note">After an answer:</p>
<div {@attach approve}>
  <Activate {server} />
</div>

<style lang="scss">
.note {
  padding: var(--bc-space-5) var(--bc-space-7);
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
}
</style>
