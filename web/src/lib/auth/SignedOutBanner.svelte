<script lang="ts">
import { useSignIn } from '#lib/stores/sign-in.svelte.ts';

interface Props {
  /** The height the banner takes up, which is 0 while it does not show. */
  height?: number;
}

/**
 * Says that the sign-in has expired, until a request succeeds again. The link
 * opens a new tab, so this one keeps its unsaved edits.
 */
let { height = $bindable(0) }: Props = $props();

const signIn = useSignIn();
</script>

<div class="strip" bind:offsetHeight={height}>
  {#if signIn.lapsed}
    <p role="alert" class="banner">
      Your sign-in has expired.
      <a href={signIn.href} target="_blank">Sign in</a>
    </p>
  {/if}
</div>

<style lang="scss">
.strip {
  /* Above the backdrop of an overlay, so the link stays in reach. */
  position: relative;
  z-index: 901;
  flex-shrink: 0;
}

.banner {
  margin: 0;
  padding: var(--bc-space-3) var(--bc-space-7);
  border-left: 3px solid var(--bc-bad);
  background: var(--bc-bad-soft);
  color: var(--bc-bad);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
}

a {
  margin-left: var(--bc-space-3);
  color: inherit;
  font-weight: 600;
}
</style>
