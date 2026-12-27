<script lang="ts">
/** A failed load or command, set apart from an empty state. */
const { message }: { message: string } = $props();
</script>

<p role="alert" class="banner">{message}</p>

<style lang="scss">
.banner {
  border-left: 3px solid var(--bc-bad);
  background: var(--bc-bad-soft);
  color: var(--bc-bad);
  padding: var(--bc-space-3) var(--bc-space-4);
  border-radius: var(--bc-radius-card);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  margin: 0;
}
</style>
