<script lang="ts">
import { ApiError, type ReportDefinitionInfo } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import SkeletonBar from '#lib/components/SkeletonBar.svelte';
import type { Resource } from '#lib/resource.svelte.ts';
import type { Description } from './requests.svelte.ts';

interface Props {
  /** The saved reports, by name, or the state of loading them. */
  definitions: Pick<Resource<unknown, ReportDefinitionInfo[]>, 'value' | 'error'>;
  /** What each installed report says of itself, by name; empty until they load. */
  descriptions: ReadonlyMap<string, Description>;
  /** The address of the report `name`. */
  href: (name: string) => string;
}

/** The saved reports, each a link to its page if its plugin is installed. */
const { definitions, descriptions, href }: Props = $props();

const SKELETON_CARDS = [0, 1, 2];
</script>

{#snippet card({ name, reporter, installed }: ReportDefinitionInfo)}
  {const found = $derived(installed ? descriptions.get(name) : undefined)}
  {const info = $derived(found instanceof ApiError ? undefined : found)}
  <h2>{info?.title ?? name}</h2>
  {#if info && info.title !== name}
    <p class="name">{name}</p>
  {/if}
  {#if !installed}
    <p>reporter {reporter} is not installed</p>
  {:else if found instanceof ApiError}
    <p class="failed">{found.message}</p>
  {:else if info}
    <p>{info.description}</p>
  {/if}
{/snippet}

<div class="page reports">
  <h1>reports</h1>
  {#if definitions.error}
    <ErrorBanner
      message={`Couldn't load the reports: ${definitions.error.message}${
        definitions.value === undefined ? '' : '. The list below is from before it.'
      }`}
    />
  {/if}
  {#if definitions.value?.length === 0}
    <p>// no reports. create one with: <code>borrow-checker report definition create</code></p>
  {:else if definitions.value}
    <ul>
      {#each definitions.value as definition (definition.id)}
        <li>
          {#if definition.installed}
            <a class="card" href={href(definition.name)}>{@render card(definition)}</a>
          {:else}
            <div class="card missing">{@render card(definition)}</div>
          {/if}
        </li>
      {/each}
    </ul>
  {:else if !definitions.error}
    <div role="status" aria-label="loading the reports">
      <ul>
        {#each SKELETON_CARDS as i (i)}
          <li class="card"><SkeletonBar width="8rem" /><SkeletonBar width="100%" /></li>
        {/each}
      </ul>
    </div>
  {/if}
</div>

<style lang="scss">
@use 'mixins/focus';

.reports {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-5);
  max-width: 1100px;
}

h1 {
  font-size: var(--bc-text-page-title);
  color: var(--bc-ink);
}

ul {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 320px), 1fr));
  gap: var(--bc-space-4);
  list-style: none;
  padding: 0;
}

code { color: var(--bc-ink); }

.card {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-2);
  height: 100%;
  padding: var(--bc-space-6);
  background: var(--bc-surface);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-card);
  color: var(--bc-ink-soft);
  overflow-wrap: anywhere;
}

a.card {
  text-decoration: none;

  &:hover { border-color: var(--bc-border-strong); }
  &:focus-visible { @include focus.focus-ring(2px); }
}

h2 {
  font-size: var(--bc-text-section);
  font-weight: 600;
  color: var(--bc-ink);
}

.missing h2 { color: var(--bc-ink-mute); }

.name {
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
}

.failed { color: var(--bc-bad); }
</style>
