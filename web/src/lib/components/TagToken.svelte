<script lang="ts">
interface Props {
  label: string;
  /** The custom property that holds the colour. */
  tone?: `--bc-${string}`;
}

const { label, tone = '--bc-string' }: Props = $props();
</script>

<span class="tag" style:--tone={`var(${tone})`}>{label}</span>

<style lang="scss">
.tag {
  display: inline-flex;
  align-items: center;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  padding: 1px var(--bc-space-1);
  border-radius: var(--bc-radius-tag);
  color: var(--tone);
  background-color: color-mix(in srgb, var(--tone) 12%, transparent);
}
</style>
