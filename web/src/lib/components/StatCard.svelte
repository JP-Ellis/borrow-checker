<script lang="ts">
import AttentionMark from './AttentionMark.svelte';

interface Props {
  /** The eyebrow above the value, such as `inflow (30d)`. */
  label: string;
  value: string;
  /** A second line below the value. */
  sub?: string;
  /** The value's colour. */
  tone?: 'good' | 'bad' | 'warn' | 'neutral';
  /** Whether a `!` follows the value. */
  marked?: boolean;
  testid?: string;
}

const { label, value, sub, tone = 'neutral', marked = false, testid }: Props = $props();
</script>

<div class="card" data-testid={testid}>
  <span class="label">{label}</span>
  <span class={['value', tone]}
    >{value}{#if marked}
      {' '}<AttentionMark />
    {/if}</span
  >
  {#if sub !== undefined}
    <span class="sub">{sub}</span>
  {/if}
</div>

<style lang="scss">
.card {
  /* Each card claims 1/cols of the row, then a short last row grows to fill. */
  flex: 1 1 calc(
    (100% - (var(--stat-cols, 4) - 1) * var(--bc-space-4)) / var(--stat-cols, 4)
  );
  min-width: 160px;
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
  padding: var(--bc-space-4) var(--bc-space-5);
  background: var(--bc-bg);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-card);
}

.label {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-dim);
  text-transform: uppercase;
  letter-spacing: 0.07em;
  overflow-wrap: anywhere;
}

.value {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-section);
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.2px;
  overflow-wrap: anywhere;
}

.sub {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-comment);
}

.good { color: var(--bc-good); }
.bad { color: var(--bc-bad); }
.warn { color: var(--bc-warn); }
.neutral { color: var(--bc-ink); }
</style>
