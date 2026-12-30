<script lang="ts">
import { onMount, tick, untrack } from 'svelte';
import { call } from '#lib/api/generated/contract.ts';
import AccountPathLabel from '#lib/components/AccountPathLabel.svelte';
import { today } from '#lib/period.ts';
import { useCatalog } from '#lib/stores/catalog.svelte.ts';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import type { PaletteEdit } from '#lib/stores/palette.svelte.ts';
import {
  acceptSuggestion,
  analysePalette,
  enterPalette,
  type PaletteInput,
  type PlacedText,
  type StoredValues,
  type TextRange,
} from '#lib/wasm.ts';

/**
 * The open palette: a text editor for the query language. `bc-wasm` decides
 * what it shows and what its keys do.
 */
interface Props {
  /** What it opens on, fixed while it is mounted. */
  edit: PaletteEdit;
  onclose: () => void;
}

/** The most stored values one fetch asks for. */
const VALUE_LIMIT = 50;
/** How long typing must pause before stored values are fetched. */
const VALUE_DEBOUNCE_MS = 150;

const { edit, onclose }: Props = $props();
const filter = useFilter();
const catalog = useCatalog();

let text = $state(untrack(() => edit.text));
let cursor = $state(untrack(() => edit.text.length));
let selected = $state(0);
let stored = $state.raw<StoredValues | null>(null);
let field: HTMLInputElement;
let backdrop: HTMLElement;

const input: PaletteInput = $derived({
  text,
  cursor,
  catalog_failed: catalog.failed,
  today: today(),
  stored,
});
const view = $derived(analysePalette(input, catalog.snapshot));
const hasOptions = $derived(view.suggestions.length > 0);
/** What the user has typed of the account an account row completes. */
const typedPath = $derived(text.slice(view.typed.start, view.typed.end).replace(/^"+/, ''));

onMount(() => {
  field.focus();
  field.setSelectionRange(cursor, cursor);
  // An account renamed elsewhere must resolve as the server will see it.
  catalog.refresh();
});

// MARK: Stored values

const wantedKey = $derived(view.lookup?.key);
const wantedNeedle = $derived(view.lookup?.needle);

$effect(() => {
  const key = wantedKey;
  const needle = wantedNeedle;
  if (key === undefined || needle === undefined) return;
  if (untrack(() => stored?.key === key && stored.needle === needle)) return;
  let live = true;
  const load = async () => {
    let next: StoredValues | null = null;
    try {
      const { value } = await call('metadata_values', { key, needle, limit: VALUE_LIMIT });
      next = { key, needle, values: value };
    } catch (cause) {
      console.warn('the stored values did not load', cause);
    }
    // A failure offers no values, and the next change of text fetches again.
    if (live) stored = next;
  };
  const timer = setTimeout(load, VALUE_DEBOUNCE_MS);
  return () => {
    live = false;
    clearTimeout(timer);
  };
});

// MARK: Input

/** Keeps the highlight under the input's text. */
function syncScroll() {
  backdrop.scrollLeft = field.scrollLeft;
}

$effect(() => {
  void view;
  syncScroll();
});

const isSame = (a: TextRange, b: TextRange) => a.start === b.start && a.end === b.end;

/** Follows the caret. In another token it highlights the first suggestion. */
function readCursor() {
  const before = view;
  cursor = field.selectionStart ?? 0;
  if (!isSame(view.replace, before.replace) || !isSame(view.typed, before.typed)) selected = 0;
}

function oninput() {
  text = field.value;
  cursor = field.selectionStart ?? 0;
  selected = 0;
}

/** Shows `next` with its caret, and focuses the input. */
function place(next: PlacedText) {
  field.value = next.text;
  field.setSelectionRange(next.cursor, next.cursor);
  field.focus();
  ({ text, cursor } = next);
  selected = 0;
}

// MARK: Actions

function pick(index: number) {
  const next = acceptSuggestion(input, catalog.snapshot, index);
  if (next !== null) place(next);
}

/** Commits `query` where the edit points. Only an append stays open. */
function commit(query: string) {
  const isAppend = edit.target.kind === 'append';
  if (isAppend && query === '') return;
  filter.commit(edit.target, query);
  if (isAppend) place({ text: '', cursor: 0 });
  else onclose();
}

function enter() {
  const outcome = enterPalette(input, catalog.snapshot, selected);
  if ('commit' in outcome) commit(outcome.commit);
  else place(outcome.edit);
}

/** Moves the highlight, and scrolls its row into the list's view. */
async function move(index: number) {
  selected = Math.max(0, Math.min(index, view.suggestions.length - 1));
  await tick();
  document.getElementById(`palette-opt-${selected}`)?.scrollIntoView({ block: 'nearest' });
}

function onkeydown(event: KeyboardEvent) {
  switch (event.key) {
    case 'Escape':
      onclose();
      break;
    case 'ArrowDown':
      void move(selected + 1);
      break;
    case 'ArrowUp':
      void move(selected - 1);
      break;
    case 'Tab':
      // With nothing to insert, Tab moves the focus.
      if (!hasOptions) return;
      pick(selected);
      break;
    case 'Enter':
      enter();
      break;
    default:
      return;
  }
  event.preventDefault();
}
</script>

<!-- biome-ignore lint/a11y/noStaticElementInteractions: Escape in the input closes it too -->
<div
  class="overlay"
  role="presentation"
  onclick={(event) => {
    if (event.target === event.currentTarget) onclose();
  }}
>
  <div class="modal" role="dialog" aria-label="Command palette" aria-modal="true">
    <div class="field">
      <div bind:this={backdrop} class="backdrop" aria-hidden="true" data-testid="palette-highlight">
        {#each view.segments as { text: run, kind, mark }, i (i)}
          <span
            class={[kind && `tok_${kind}`, mark && `mark_${mark}`]}
            data-kind={kind}
            data-mark={mark}
            >{run}</span
          >
        {/each}
      </div>
      <input
        bind:this={field}
        class="input"
        type="text"
        role="combobox"
        placeholder="search or filter"
        aria-label="Search filters"
        aria-expanded={hasOptions}
        aria-controls="palette-listbox"
        aria-activedescendant={hasOptions ? `palette-opt-${selected}` : undefined}
        aria-describedby="palette-hint"
        autocomplete="off"
        spellcheck="false"
        value={text}
        {oninput}
        {onkeydown}
        onkeyup={readCursor}
        onclick={readCursor}
        onscroll={syncScroll}
      >
    </div>
    <div id="palette-hint" class="hint" data-testid="palette-hint" aria-live="polite">
      {#each view.hints as line, i (i)}
        <div class={`hint_${line.severity ?? 'hint'}`} data-severity={line.severity}>
          {line.text}
        </div>
      {/each}
    </div>
    <div id="palette-listbox" class="list" role="listbox" aria-label="Filter">
      {#each view.suggestions as { insert, label, detail, is_account }, i (i)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- biome-ignore lint/a11y/useKeyWithClickEvents: the input keeps the focus and handles the keys -->
        <div
          class={['item', i === selected && 'item_selected']}
          id={`palette-opt-${i}`}
          role="option"
          tabindex="-1"
          aria-selected={i === selected}
          data-insert={insert}
          onmousedown={(event) => event.preventDefault()}
          onclick={() => pick(i)}
          // `mouseenter` also fires when a row appears under a resting pointer.
          onmousemove={() => {
            selected = i;
          }}
        >
          <span class="item_name"
            >{#if is_account}
              <AccountPathLabel path={label} query={typedPath} />
            {:else}
              {label}
            {/if}</span
          >{#if detail !== ''}
            <span class="item_detail">{detail}</span>
          {/if}
        </div>
      {/each}
    </div>
  </div>
</div>

<style lang="scss">
@use './query-marks';

.overlay {
  position: fixed;
  inset: 0;
  background: oklch(0 0 0 / 0.5);
  z-index: 900;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  /* Below the sign-in banner while it shows. */
  padding-top: calc(var(--bc-banner-end, 0px) + var(--bc-space-9));
  padding-bottom: var(--bc-space-4);
}

.modal {
  display: flex;
  flex-direction: column;
  /* The list scrolls within the room the window leaves. */
  max-height: 100%;
  width: 100%;
  max-width: 560px;
  background: var(--bc-surface);
  border: 1px solid var(--bc-border-strong);
  border-radius: var(--bc-radius-card);
  overflow: hidden;
  box-shadow: 0 8px 32px oklch(0 0 0 / 0.4);
}

/* The input and its highlight share a box, font and padding so each coloured
   run sits under its characters. */
.field {
  flex-shrink: 0;
  position: relative;
  border-bottom: 1px solid var(--bc-border);
}

.backdrop,
.input {
  padding: var(--bc-space-4) var(--bc-space-5);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  white-space: pre;
  box-sizing: border-box;
}

.backdrop {
  position: absolute;
  inset: 0;
  overflow: hidden;
  pointer-events: none;
  color: var(--bc-ink);
}

.input {
  position: relative;
  width: 100%;
  background: transparent;
  border: none;
  outline: none;
  color: transparent;
  caret-color: var(--bc-ink);

  &::placeholder {
    color: var(--bc-ink-dim);
  }
}

.tok_field {
  color: var(--bc-fn);
}

.tok_key {
  color: var(--bc-type);
}

.tok_operator {
  color: var(--bc-keyword);
}

.tok_keyword {
  color: var(--bc-keyword);
}

.tok_value {
  color: var(--bc-string);
}

.tok_text {
  color: var(--bc-ink);
}

.tok_paren {
  color: var(--bc-ink-dim);
}

@include query-marks.classes;

.hint {
  flex-shrink: 0;
  padding: var(--bc-space-2) var(--bc-space-5);
  border-bottom: 1px solid var(--bc-border);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
}

.hint_hint {
  color: var(--bc-ink-dim);
}

.hint_error {
  color: var(--bc-bad);
}

.hint_warning {
  color: var(--bc-warn);
}

.list {
  min-height: 0;
  max-height: 400px;
  overflow-y: auto;
}

.item {
  display: flex;
  align-items: center;
  gap: var(--bc-space-4);
  padding: var(--bc-space-3) var(--bc-space-5);
  cursor: pointer;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink-soft);

  &:hover {
    background: var(--bc-surface-alt);
  }
}

.item_selected {
  background: var(--bc-surface-accent);
  color: var(--bc-accent);
}

.item_name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.item_detail {
  color: var(--bc-ink-dim);
  font-size: var(--bc-text-caption);
}
</style>
