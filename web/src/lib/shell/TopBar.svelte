<script lang="ts">
import type { Attachment } from 'svelte/attachments';
import { on } from 'svelte/events';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import { useNewTransaction } from '#lib/stores/new-transaction.svelte.ts';
import { usePalette } from '#lib/stores/palette.svelte.ts';
import { chips } from '#lib/wasm.ts';
import FilterChips from './FilterChips.svelte';

/** `pathname` is the current page, which marks the active tab. */
const { pathname }: { pathname: string } = $props();

const PRIMARY = [
  ['dashboard', '/'],
  ['accounts', '/accounts'],
  ['budget', '/budget'],
] as const;
/** The tabs a narrow screen moves into the ⋯ menu. */
const OVERFLOW = [
  ['import', '/import'],
  ['reports', '/reports'],
  ['plugins', '/plugins'],
  ['settings', '/settings'],
] as const;

const filter = useFilter();
const palette = usePalette();
const newTransaction = useNewTransaction();
const filterCount = $derived(chips(filter.filter.query ?? '', null).length);

function isActive(href: string): boolean {
  return href === '/' ? pathname === '/' : pathname.startsWith(href);
}

/**
 * Closes the menu on any change of page and on any click inside it. A click on
 * a link does not light-dismiss a popover, and the current page's own link
 * changes no page.
 */
const closing: Attachment<HTMLElement> = (menu) => {
  void pathname;
  menu.hidePopover();
  return on(menu, 'click', () => menu.hidePopover());
};

/** Closes the folded chips once the palette opens, which they would cover. */
const underPalette: Attachment<HTMLElement> = (menu) => {
  if (palette.edit !== null) menu.hidePopover();
};
</script>

{#snippet tab(name: string, href: string, testid: string, overflow: boolean)}
  <a
    href={filter.href(href)}
    class={[
      'top-bar__tab',
      overflow && 'top-bar__tab--overflow',
      isActive(href) && 'top-bar__tab--active',
    ]}
    aria-current={isActive(href) ? 'page' : undefined}
    data-testid={testid}
    >{name}</a
  >
{/snippet}

<header class="top-bar">
  <div class="top-bar__logo">
    <span class="top-bar__logo-mark" aria-hidden="true">$</span>
    <!-- biome-ignore lint/a11y/useAriaPropsSupportedByRole: a reader that honours it hears one word -->
    <span class="top-bar__wordmark" aria-label="borrow-checker"
      >borrow<span class="top-bar__hyphen">-</span>checker</span
    >
  </div>

  <nav class="top-bar__nav" aria-label="main navigation">
    {#each PRIMARY as [name, href] (name)}
      {@render tab(name, href, `nav-${name}`, false)}
    {/each}
    {#each OVERFLOW as [name, href] (name)}
      {@render tab(name, href, `nav-${name}`, true)}
    {/each}
    <button
      type="button"
      class={[
        'top-bar__tab top-bar__more',
        OVERFLOW.some(([, href]) => isActive(href)) && 'top-bar__tab--active',
      ]}
      popovertarget="bc-nav-more"
      aria-label="more pages"
      data-testid="nav-more"
    >
      ⋯
    </button>
    <div id="bc-nav-more" class="top-bar__menu" popover="auto" {@attach closing}>
      {#each OVERFLOW as [name, href] (name)}
        {@render tab(name, href, `nav-more-${name}`, false)}
      {/each}
    </div>
  </nav>

  <div class="top-bar__filters"><FilterChips /></div>
  {#if filterCount > 0}
    <button
      type="button"
      class="top-bar__filter-more"
      popovertarget="bc-filter-more"
      data-testid="filter-more"
      aria-label={filterCount === 1 ? '1 filter' : `${filterCount} filters`}
    >
      {filterCount} ▾
    </button>
    <div id="bc-filter-more" class="top-bar__menu" popover="auto" {@attach underPalette}>
      <FilterChips testid="filter-more-chips" />
    </div>
  {/if}

  <button
    type="button"
    class="top-bar__new"
    aria-label="New transaction"
    data-testid="new-transaction"
    onclick={() => newTransaction.open()}
  >
    <span aria-hidden="true">+</span>
    <span class="top-bar__new-label">New transaction</span>
  </button>

  <button
    type="button"
    class="top-bar__search"
    aria-label="open command palette (⌘K)"
    onclick={() => palette.openBlank()}
  >
    <span class="top-bar__search-icon" aria-hidden="true">⌕</span>
    <span class="top-bar__search-prompt">› search, filter, or ⌘K…</span>
    <kbd class="top-bar__kbd">⌘K</kbd>
  </button>

  <!-- biome-ignore lint/a11y/useAriaPropsSupportedByRole: a reader that honours it hears what "jp" is -->
  <div class="top-bar__avatar" aria-label="user: jp">jp</div>
</header>
