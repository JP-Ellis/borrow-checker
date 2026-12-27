<script lang="ts">
interface Card {
  title: string;
  path: string;
  description: string;
}

/** A page of links to other QA pages. */
const { heading, cards }: { heading: string; cards: readonly Card[] } = $props();
</script>

<div class="index">
  <h1>// {heading}</h1>
  <div class="grid">
    {#each cards as { title, path, description } (path)}
      <a href={path}>
        <div class="title">{title}</div>
        <div class="description">{description}</div>
      </a>
    {/each}
  </div>
</div>

<style lang="scss">
.index {
  padding: 24px;
  max-width: 960px;
}

h1 {
  font-family: var(--bc-font-mono);
  font-size: 14px;
  color: var(--bc-ink-mute);
  margin-bottom: 24px;
}

.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
  gap: 8px;
}

a {
  display: block;
  padding: 12px 16px;
  background: var(--bc-surface);
  border: 1px solid var(--bc-border);
  border-radius: 4px;
  text-decoration: none;
  color: inherit;
}

.title {
  font-family: var(--bc-font-mono);
  font-size: 13px;
  color: var(--bc-ink);
  margin-bottom: 4px;
}

.description {
  font-size: 11px;
  color: var(--bc-ink-mute);
}
</style>
