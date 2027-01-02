<script lang="ts">
import type { AccountRef } from '#lib/api/generated/contract.ts';
import AccountPathLabel from './AccountPathLabel.svelte';
import { filterAccounts } from './account-path.ts';
import Menu from './Menu.svelte';

interface Props {
  /** Every account on offer, each named by its full path. */
  accounts: readonly AccountRef[];
  /** The chosen account, whose name Escape restores. It need not be on offer. */
  account: AccountRef | null;
  /**
   * What the box holds. It differs from the account's name once the user types,
   * and stays so until they pick one or press Escape.
   */
  text: string;
  onpick: (account: AccountRef) => void;
  /** The input's `id`, for a label beside it. */
  id?: string;
  /** The `id` of a message about the value. */
  describedby?: string | undefined;
  /**
   * Runs on Enter in a blank box. Without it, Enter there picks the first
   * account.
   */
  onclear?: () => void;
}

/**
 * A text box that suggests accounts. It never creates one, since a typo would
 * become an account. With no match it links to the settings in a new tab, so the
 * form around it keeps its input.
 */
let {
  accounts,
  account,
  text = $bindable(),
  onpick,
  id: inputId,
  describedby,
  onclear,
}: Props = $props();

const id = $props.id();
let open = $state(false);
let highlighted = $state(0);
/** The account that Enter picks before an arrow key moves; -1 for none. */
const first = $derived(onclear !== undefined && text.trim() === '' ? -1 : 0);
const matches = $derived(open ? filterAccounts(accounts, text) : []);

function show() {
  // The box can already hold a chosen account, which Enter must not change.
  const chosen = filterAccounts(accounts, text).findIndex((match) => match.id === account?.id);
  highlighted = chosen === -1 ? first : chosen;
  open = true;
}

function type(typed: string) {
  text = typed;
  highlighted = first;
  open = true;
}

function pick(picked: AccountRef) {
  text = picked.name;
  open = false;
  onpick(picked);
}

function onkeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    text = account?.name ?? '';
    // A closed menu leaves the key to the form, which may discard on it.
    if (!open) return;
    open = false;
    event.stopPropagation();
  } else if (matches.length === 0) {
    return;
  } else if (event.key === 'ArrowDown') {
    highlighted = Math.min(highlighted + 1, matches.length - 1);
  } else if (event.key === 'ArrowUp') {
    highlighted = Math.max(highlighted - 1, 0);
  } else if (event.key === 'Enter') {
    const match = matches[highlighted];
    if (match !== undefined) pick(match);
    else onclear?.();
    open = false;
  } else {
    return;
  }
  event.preventDefault();
}
</script>

<div class="picker">
  <input
    id={inputId}
    aria-describedby={describedby}
    bind:value={() => text, type}
    onfocus={show}
    onblur={() => {
      open = false;
    }}
    {onkeydown}
    data-testid="account-input"
    role="combobox"
    aria-autocomplete="list"
    aria-expanded={open}
    aria-controls={`${id}-menu`}
    aria-activedescendant={matches[highlighted] && `${id}-${highlighted}`}
  >
  {#if matches.length > 0}
    <Menu listbox={`${id}-menu`}>
      {#each matches as match, i (match.id)}
        <li
          id={`${id}-${i}`}
          class={['choice', i === highlighted && 'highlighted']}
          // biome-ignore lint/a11y/noNoninteractiveElementToInteractiveRole: its parent is a listbox
          role="option"
          aria-selected={i === highlighted}
          tabindex="-1"
          // `mouseenter` also fires when the menu opens under a resting pointer.
          onmousemove={() => {
            highlighted = i;
          }}
          onmousedown={() => pick(match)}
        >
          <AccountPathLabel path={match.name} query={text} />
        </li>
      {/each}
    </Menu>
  {:else if open}
    <Menu>
      <li class="none">
        // no account matches —
        <a
          href="/settings?section=accounts"
          target="_blank"
          rel="noopener"
          onclick={() => {
            open = false;
          }}
          >manage accounts ↗</a
        >
      </li>
    </Menu>
  {/if}
</div>

<style lang="scss">
@use 'mixins/focus';

.picker {
  position: relative;
  display: inline-block;
  width: 100%;
}

input {
  width: 100%;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-string);
  background: transparent;
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1) var(--bc-space-2);
}

.choice {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink);
  padding: var(--bc-space-1) var(--bc-space-2);
  border-radius: var(--bc-radius-control);
  cursor: pointer;

  &.highlighted { background: var(--bc-accent-soft); }
  &:hover { background: var(--bc-surface-accent); }
}

.none {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-comment);
  padding: var(--bc-space-1) var(--bc-space-2);
}

a {
  color: var(--bc-accent);

  &:focus-visible { @include focus.focus-ring(2px); }
}
</style>
