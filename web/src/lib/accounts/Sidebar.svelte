<script lang="ts">
import type { SvelteSet } from 'svelte/reactivity';
import type { AccountNode } from '#lib/api/generated/contract.ts';
import { amountTone, displayMetaFor } from '#lib/display-meta.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import { formatAmount } from '#lib/wasm.ts';
import { rowFigure } from './figure.ts';
import { type AccountBranch, accountTree, flatten } from './tree.ts';

interface Props {
  nodes: readonly AccountNode[];
  selectedId: string | undefined;
  /** Shows one dot per account in place of the tree. */
  collapsed: boolean;
  /** The ids whose children show. A chevron adds or removes its account. */
  expanded: SvelteSet<string>;
  /** Whether a row shows its subtree's total or its own balance. */
  includeDescendants: boolean;
}

/**
 * The account tree with balances. A narrow screen shows the dots instead, as a
 * button that opens the tree in a drawer.
 */
const { nodes, selectedId, collapsed, expanded, includeDescendants }: Props = $props();

const filter = useFilter();
const currencies = useCurrencies();
const roots = $derived(accountTree(nodes));
const dots = $derived(flatten(roots));
let drawer: HTMLElement;

function toggle(id: string) {
  if (!expanded.delete(id)) expanded.add(id);
}

function figure(node: AccountNode) {
  const { amount, extra, archived } = rowFigure(node, includeDescendants);
  if (amount === null) return { text: '—', negative: false, extra, archived };
  const meta = displayMetaFor(amount.currency_code, currencies.list);
  return {
    text: formatAmount(amount, meta, 'compact'),
    negative: amountTone(amount.value) === 'negative',
    extra,
    archived,
  };
}
</script>

{#snippet row(node: AccountNode)}
  {const { text, negative, extra, archived } = $derived(figure(node))}
  {const active = $derived(node.id === selectedId)}
  <a
    href={filter.href(`/accounts/${node.id}`)}
    class={['row', node.closed_on !== null && 'row_closed', active && 'row_active']}
    aria-current={active ? 'page' : undefined}
    onclick={() => drawer.hidePopover()}
    ><span class="row_label"
      ><span class="row_name">{node.name}</span>{#if node.closed_on !== null}
        <span class="row_note">closed {node.closed_on}</span>
      {/if}{#if archived}
        <span class="row_note">includes archived</span>
      {/if}</span
    ><span class={negative ? 'bal_neg' : 'bal'}
      >{text}{#if extra > 0}
        <span class="badge" title={`+${extra} more ${extra === 1 ? 'commodity' : 'commodities'}`}
          >+{extra}</span
        >
      {/if}</span
    ></a
  >
{/snippet}

{#snippet branches(level: readonly AccountBranch[], depth: number)}
  {#each level as { node, children } (node.id)}
    {const open = $derived(expanded.has(node.id))}
    <div style:--depth={depth}>
      <div class="row_line">
        {#if children.length > 0}
          <button
            type="button"
            class="chevron"
            aria-expanded={open}
            aria-label={`toggle ${node.name}`}
            onclick={() => toggle(node.id)}
          >
            {open ? '▾' : '▸'}
          </button>
        {:else}
          <span class="chevron_spacer" aria-hidden="true"></span>
        {/if}
        {@render row(node)}
        {#if depth === 0}
          {const kind = $derived(node.account_type.toLowerCase())}
          <a
            href={`/settings?section=accounts&new=${kind}`}
            class="add"
            aria-label={`new ${kind} account`}
            title={`new ${kind} account`}
            >+</a
          >
        {/if}
      </div>
      {#if open}
        {@render branches(children, depth + 1)}
      {/if}
    </div>
  {/each}
{/snippet}

<nav class="sidebar_nav" aria-label="account navigation">
  {#if collapsed}
    <div class="rail">
      {#each dots as { node, path } (node.id)}
        <!-- biome-ignore lint/a11y/useAnchorContent: `aria-label` names the dot -->
        <a
          href={filter.href(`/accounts/${node.id}`)}
          class={['dot', node.id === selectedId && 'dot_active']}
          aria-current={node.id === selectedId ? 'page' : undefined}
          aria-label={path}
          title={path}
        ></a>
      {/each}
    </div>
  {:else}
    <div class="tree">{@render branches(roots, 0)}</div>
  {/if}
</nav>

<button
  type="button"
  class="mobile_trigger"
  popovertarget="bc-sidebar-drawer"
  aria-label="Open account navigation"
>
  <span class="rail">
    {#each dots as { node, path } (node.id)}
      <span class="dot" aria-hidden="true" title={path}></span>
    {/each}
  </span>
</button>

<nav
  bind:this={drawer}
  id="bc-sidebar-drawer"
  class="drawer"
  popover="auto"
  aria-label="account navigation"
>
  <div class="tree">{@render branches(roots, 0)}</div>
</nav>

<style lang="scss">
@use 'mixins/focus';
@use 'tokens/breakpoints' as bp;

.sidebar_nav {
  height: 100%;
  display: flex;
  flex-direction: column;
}

/* MARK: Dot rail */

.rail {
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: var(--bc-space-4) 0;
  gap: var(--bc-space-3);
}

.dot {
  display: block;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--bc-border-strong);
  transition: background var(--bc-duration-fast) var(--bc-ease-out);

  &:hover { background: var(--bc-ink-mute); }

  &.dot_active { background: var(--bc-accent); }
}

/* MARK: Full tree */

.tree { padding: var(--bc-space-3) 0; }

.row_line {
  display: flex;
  align-items: center;
  padding-left: calc(var(--bc-space-3) + var(--depth) * var(--bc-space-5));
}

.chevron,
.chevron_spacer {
  flex: 0 0 var(--bc-space-7);
  width: var(--bc-space-7);
  height: var(--bc-space-7);
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.chevron {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-dim);
  background: none;
  border: none;
  padding: 0;
  cursor: pointer;

  &:hover { color: var(--bc-ink); }
}

.badge {
  margin-left: var(--bc-space-1);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-dim);
}

.row {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: var(--bc-space-2) var(--bc-space-5) var(--bc-space-2) var(--bc-space-2);
  flex: 1 1 auto;
  min-width: 0;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink-soft);
  text-decoration: none;
  transition: background var(--bc-duration-fast) var(--bc-ease-out);

  &:hover { background: var(--bc-surface-alt); }
}

.row_active {
  background: var(--bc-accent-soft);
  color: var(--bc-accent);
}

.row_closed .row_name { color: var(--bc-ink-mute); }

.row_label {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.row_name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row_note {
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-mute);
}

.bal,
.bal_neg {
  font-size: var(--bc-text-caption);
  flex-shrink: 0;
}

.bal { color: var(--bc-comment); }
.bal_neg { color: var(--bc-bad); }

/* MARK: Root add link */

/* Transparent until its row is hovered or holds focus, so it stays in the
   tab order. */
.add {
  flex: 0 0 var(--bc-space-7);
  width: var(--bc-space-7);
  height: var(--bc-space-7);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink-dim);
  text-decoration: none;
  opacity: 0;
  transition: opacity var(--bc-duration-fast) var(--bc-ease-out);

  &:hover { color: var(--bc-accent); }
  &:focus-visible { @include focus.focus-ring(2px); }
}

.row_line:hover .add,
.row_line:focus-within .add { opacity: 1; }

/* MARK: Narrow screens */

.mobile_trigger {
  display: none;
  flex-direction: column;
  align-items: center;
  padding: var(--bc-space-4) 0;
  gap: var(--bc-space-3);
  background: none;
  border: none;
  cursor: pointer;
  height: 100%;
  width: 100%;
}

@media (max-width: #{bp.$bp-md - 1px}) {
  .mobile_trigger { display: flex; }
  .sidebar_nav { display: none; }
}

.drawer {
  /* Reset UA popover styles */
  margin: 0;
  padding: 0;
  border: none;

  position: fixed;
  inset-block: 0;
  inset-inline-start: 0;
  width: 220px;
  height: 100%;
  overflow-y: auto;
  background: var(--bc-surface);
  border-inline-end: 1px solid var(--bc-border);

  /* Slides in from the left */
  translate: -100% 0;
  transition:
    translate var(--bc-duration) var(--bc-ease-out),
    display var(--bc-duration) var(--bc-ease-out) allow-discrete,
    overlay var(--bc-duration) var(--bc-ease-out) allow-discrete;

  &:popover-open { translate: 0 0; }

  @starting-style {
    &:popover-open { translate: -100% 0; }
  }
}
</style>
