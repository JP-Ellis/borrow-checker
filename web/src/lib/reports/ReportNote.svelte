<script lang="ts">
import type { ReportNote } from '#lib/api/generated/contract.ts';
import AttentionMark from '#lib/components/AttentionMark.svelte';
import { needsAttention } from './cell.ts';

/** A line of a report's own text. */
const { note }: { note: ReportNote } = $props();

const marked = $derived(needsAttention(note.tone));
</script>

<p class={note.tone} role={marked ? 'note' : undefined}>
  {#if marked}
    <AttentionMark />{' '}
  {/if}{note.text}
</p>

<style lang="scss">
p {
  font-size: var(--bc-text-body);
  overflow-wrap: anywhere;
}

.neutral { color: var(--bc-ink-soft); }
.good { color: var(--bc-good); }
.warn { color: var(--bc-warn); }
.bad { color: var(--bc-bad); }
</style>
