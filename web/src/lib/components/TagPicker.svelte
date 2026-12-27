<script lang="ts">
import { ApiError, call, type TagInfo } from '#lib/api/generated/contract.ts';
import Chip from './Chip.svelte';
import Menu from './Menu.svelte';
import TagToken from './TagToken.svelte';
import { filterTags, newTagPath } from './tags.ts';

interface Props {
  /** The chosen tags. */
  tags: readonly TagInfo[];
  /** Every tag on offer, one per id. */
  known: readonly TagInfo[];
  onchange: (tags: TagInfo[]) => void;
  /** Receives a tag made here, to add to `known`. `onchange` follows. */
  oncreated: (tag: TagInfo) => void;
  /** Sits inline with no box of its own. */
  compact?: boolean;
}

/**
 * The chosen tags as removable chips, and a box that suggests more. Text that
 * is no tag yet can be created on the server and chosen in one press.
 */
const { tags, known, onchange, oncreated, compact = false }: Props = $props();

const id = $props.id();
let query = $state('');
let open = $state(false);
let creating = false;
let failure = $state<string>();
const matches = $derived(filterTags(known, query, tags));
const newPath = $derived(newTagPath(known, query));
const shown = $derived(open && (matches.length > 0 || newPath !== null));

function add(tag: TagInfo) {
  if (!tags.some(({ id }) => id === tag.id)) onchange([...tags, tag]);
}

function remove(tag: TagInfo) {
  onchange(tags.filter(({ id }) => id !== tag.id));
}

function choose(tag: TagInfo) {
  add(tag);
  query = '';
}

async function create(path: string) {
  if (creating) return;
  creating = true;
  failure = undefined;
  const typed = query;
  try {
    const tag = { id: (await call('create_tag', { path })).value, path };
    oncreated(tag);
    add(tag);
    // The user may have gone on typing.
    if (query === typed) query = '';
  } catch (cause) {
    failure = cause instanceof ApiError ? cause.message : String(cause);
  } finally {
    creating = false;
  }
}

function onkeydown(event: KeyboardEvent) {
  // A closed menu leaves the key to the form, which may discard on it.
  if (event.key !== 'Escape' || !shown) return;
  open = false;
  event.preventDefault();
  event.stopPropagation();
}
</script>

<div class={['picker', compact && 'compact']}>
  <div class="chips">
    {#each tags as tag (tag.id)}
      <Chip variant="bare" remove={{ label: `remove ${tag.path}`, run: () => remove(tag) }}>
        <TagToken label={tag.path} />
      </Chip>
    {/each}
    <input
      bind:value={
        () => query,
        (typed) => {
          query = typed;
          open = true;
        }
      }
      onfocus={() => {
        open = true;
      }}
      onblur={() => {
        open = false;
      }}
      {onkeydown}
      data-testid="tag-input"
      placeholder="add tag"
      role="combobox"
      aria-autocomplete="list"
      aria-expanded={shown}
      aria-controls={`${id}-menu`}
    >
  </div>
  {#if shown}
    <Menu listbox={`${id}-menu`} wide>
      {#each matches as tag (tag.id)}
        <li
          class="choice"
          // biome-ignore lint/a11y/noNoninteractiveElementToInteractiveRole: its parent is a listbox
          role="option"
          aria-selected="false"
          tabindex="-1"
          onmousedown={() => choose(tag)}
        >
          {tag.path}
        </li>
      {/each}
      {#if newPath !== null}
        <li
          class="choice create"
          // biome-ignore lint/a11y/noNoninteractiveElementToInteractiveRole: its parent is a listbox
          role="option"
          aria-selected="false"
          tabindex="-1"
          onmousedown={() => create(newPath)}
        >
          create new "{newPath}"
        </li>
      {/if}
    </Menu>
  {/if}
  {#if failure !== undefined}
    <p role="alert">{failure}</p>
  {/if}
</div>

<style lang="scss">
.picker {
  position: relative;
  display: inline-block;
  width: 100%;
}

.chips {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-1);
  padding: var(--bc-space-1) var(--bc-space-2);
  background: var(--bc-surface-alt);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  min-height: calc(var(--bc-space-4) + 2px);
}

input {
  flex: 1;
  min-width: 8rem;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink);
  background: transparent;
  border: none;
  outline: none;
  padding: 0;
}

.choice {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink);
  padding: var(--bc-space-1) var(--bc-space-2);
  border-radius: var(--bc-radius-control);
  cursor: pointer;

  &:hover { background: var(--bc-surface-accent); }
}

.create {
  color: var(--bc-accent);
  border-top: 1px solid var(--bc-border);
  margin-block-start: var(--bc-space-1);
  padding-block-start: var(--bc-space-2);
}

p {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-bad);
  margin-block-start: var(--bc-space-1);
}

/* MARK: Compact */
.compact {
  display: inline-flex;
  width: auto;

  .chips {
    background: transparent;
    border: none;
    border-radius: 0;
    min-height: unset;
    padding: 0;
  }

  input {
    flex: unset;
    min-width: unset;
    width: 8ch;
    font-size: var(--bc-text-eyebrow);
  }
}
</style>
