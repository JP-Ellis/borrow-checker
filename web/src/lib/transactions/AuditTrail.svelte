<script lang="ts">
import { call } from '#lib/api/generated/contract.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import { auditRows } from './audit.ts';

/** What has happened to the transaction `id`. It loads again after each write. */
const { id }: { id: string } = $props();

const writes = useWriteEpoch();
const trail = resource(
  () => ({ id, writes: writes.value }),
  async ({ id }) => (await call('get_transaction_audit', { id })).value,
);
const rows = $derived(auditRows(trail.value ?? []));
</script>

<section aria-label="audit trail">
  <h3>Audit</h3>
  {#if trail.error}
    <p class="failure">{trail.error.message}</p>
  {:else if trail.value === undefined}
    <p>loading audit…</p>
  {/if}
  <!-- Two entries can be equal, and the trail only grows at its end. -->
  {#each rows as { time, kind, message }, i (i)}
    <div class="entry">
      <span class="time">{time}</span>
      <span class="kind">{kind}</span>
      <span class="message">{message}</span>
    </div>
  {/each}
</section>

<style lang="scss">
section {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
  font-size: var(--bc-text-caption);
}

h3 {
  margin: 0 0 var(--bc-space-1);
  font-size: var(--bc-text-eyebrow);
  font-weight: inherit;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--bc-ink-dim);
}

p {
  margin: 0;
  color: var(--bc-ink-dim);
}

.failure {
  font-family: var(--bc-font-mono);
  color: var(--bc-bad);
}

.entry {
  display: flex;
  align-items: baseline;
  gap: var(--bc-space-3);
}

.time {
  flex: 0 0 auto;
  min-width: 3rem;
  color: var(--bc-ink-dim);
  font-variant-numeric: tabular-nums;
}

.kind {
  flex: 0 0 auto;
  min-width: 5rem;
  color: var(--bc-ink-mute);
}

.message {
  flex: 1;
  color: var(--bc-ink-soft);
}
</style>
