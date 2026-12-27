<script lang="ts">
interface Props {
  /** One word: `synced`, `pending`, `error`. */
  label: string;
  /** `muted` is for the inactive or superseded: discarded, already imported. */
  tone: 'good' | 'warn' | 'bad' | 'muted';
}

const { label, tone }: Props = $props();
</script>

<span class={['pill', tone]}><span class="dot"></span>{label}</span>

<style lang="scss">
.pill {
  display: inline-flex;
  align-items: center;
  align-self: flex-start;
  gap: var(--bc-space-2);
  padding: var(--bc-space-1) var(--bc-space-3);
  border-radius: var(--bc-radius-pill);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
}

.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
  background: currentColor;
}

.good {
  background: var(--bc-good-soft);
  color: var(--bc-good);
}

.warn {
  background: var(--bc-warn-soft);
  color: var(--bc-warn);
}

.bad {
  background: var(--bc-bad-soft);
  color: var(--bc-bad);
}

.muted {
  background: var(--bc-surface-alt);
  color: var(--bc-ink-mute);
}
</style>
