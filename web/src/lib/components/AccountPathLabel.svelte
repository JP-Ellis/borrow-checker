<script lang="ts">
import { type Marked, markPath } from './account-path.ts';

interface Props {
  path: string;
  /** What to mark in the path, or `''`. */
  query: string;
  /** Whether the path takes the colour of the text around it. */
  tinted?: boolean;
}

/** An account path with its last part emphasised and what `query` found marked. */
const { path, query, tinted = false }: Props = $props();

const { prefix, leaf } = $derived(markPath(path, query));
</script>

{#snippet marked({ before, hit, after }: Marked)}
  {before}{#if hit !== ''}
    <mark>{hit}</mark>
  {/if}{after}
{/snippet}

<span class={{ label: true, tinted }}
  ><span class="prefix">{@render marked(prefix)}</span
  ><span class="leaf">{@render marked(leaf)}</span></span
>

<style lang="scss">
.label { display: inline; }

.prefix { color: var(--bc-ink-mute); }

.leaf {
  color: var(--bc-ink);
  font-weight: 600;
}

.tinted .prefix,
.tinted .leaf { color: inherit; }

mark {
  background: color-mix(in srgb, var(--bc-accent) 28%, transparent);
  color: inherit;
  border-radius: 2px;
}
</style>
