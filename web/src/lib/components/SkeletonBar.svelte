<script lang="ts">
/** Stands in for a line of text that is still loading. */
const { width }: { width: string } = $props();
</script>

<span class="bar" style:width></span>

<style lang="scss">
.bar {
  display: inline-block;
  height: 0.75em;
  border-radius: var(--bc-radius-tag);
  background: linear-gradient(
    90deg,
    var(--bc-surface-alt) 25%,
    var(--bc-surface-accent) 50%,
    var(--bc-surface-alt) 75%
  );
  background-size: 200% 100%;
  animation: shimmer var(--bc-duration-slow) ease-in-out infinite;
}

@keyframes shimmer {
  0% { background-position: 200% 0; }
  100% { background-position: -200% 0; }
}
</style>
