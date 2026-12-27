<script module lang="ts">
import type { AccountRef, MetaTypeDto } from '#lib/api/generated/contract.ts';
import type { MetaDraft } from '#lib/wasm.ts';
import type { MetaRow } from './meta-rows.ts';

/** The types a new key can take. */
const TYPES: readonly MetaTypeDto[] = [
  'text',
  'number',
  'boolean',
  'date',
  'timestamp',
  'amount',
  'account',
];

/** The longest key the server takes. */
const KEY_MAX = 64;

/** The type with its article, such as `an amount`. */
function aType(ty: MetaTypeDto): string {
  return `${ty.startsWith('a') ? 'an' : 'a'} ${ty}`;
}
</script>

<script lang="ts">
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { useMetaKeys } from '#lib/stores/meta-keys.svelte.ts';
import { metaText, seedMeta, settleMeta } from '#lib/wasm.ts';
import AccountPicker from './AccountPicker.svelte';
import Menu from './Menu.svelte';
import { classify, isEmpty, normaliseKey, registeredType, rowKey, settled } from './meta-rows.ts';

interface Props {
  row: MetaRow;
  accounts: readonly AccountRef[];
  defaultCommodity: string;
  onedit: (draft: MetaDraft) => void;
  /** The account box holds text that is not the chosen account's name, or `null` when it is again. */
  ontype: (text: string | null) => void;
  onremove: () => void;
  /** Backspace in an empty row. */
  onerase: () => void;
  /** Alt and an arrow key, in the key or the value. */
  onmove: (up: boolean, from: 'key' | 'value') => void;
  /** Enter in the value. */
  oninsert: () => void;
  /** The key is settled and the value comes next. */
  onkeydone: () => void;
}

/** One row of the metadata editor: a key with suggestions, and a control for its type. */
const {
  row,
  accounts,
  defaultCommodity,
  onedit,
  ontype,
  onremove,
  onerase,
  onmove,
  oninsert,
  onkeydone,
}: Props = $props();

const keys = useMetaKeys();
const currencies = useCurrencies();
const id = $props.id();

const shape = $derived(classify(row, keys.list));
const key = $derived(rowKey(row));
/** The controls. An untouched row shows what its first edit would start from. */
const draft = $derived(row.draft ?? seedMeta(row.source, keys.list, defaultCommodity));
const reading = $derived(settled(row));

function edit(change: Partial<MetaDraft>) {
  const next = { ...draft, ...change };
  onedit({ ...next, ty: registeredType(keys.list, next.key.trim()) ?? next.ty });
}

// MARK: Key

let open = $state(false);
let newType = $state<MetaTypeDto>('text');

const typedKey = $derived(normaliseKey(key.trim()));
const known = $derived(registeredType(keys.list, typedKey) !== undefined);
const matches = $derived(
  keys.list.filter((def) => def.key.includes(typedKey) && def.key !== typedKey),
);
const canCreate = $derived(
  !known && typedKey !== '' && settleMeta(draft, false).key_error === null,
);
const shown = $derived(open && (matches.length > 0 || canCreate));
/**
 * The highlighted suggestion, or -1 when Enter keeps the key as typed. It
 * starts again as the menu opens and as the user types.
 */
let highlighted = $derived.by(() => {
  void open;
  void typedKey;
  return known ? -1 : 0;
});

function show() {
  open = true;
}

function setKey(chosen: string, ty: MetaTypeDto) {
  edit({ key: chosen, ty });
  open = false;
  onkeydone();
}

function createKey() {
  keys.add({ key: typedKey, ty: newType, created_at: null });
  setKey(typedKey, newType);
}

/** Whether `event` was Alt and an arrow key, which move the row. */
function moves(event: KeyboardEvent, from: 'key' | 'value'): boolean {
  if (!event.altKey || (event.key !== 'ArrowUp' && event.key !== 'ArrowDown')) return false;
  onmove(event.key === 'ArrowUp', from);
  event.preventDefault();
  return true;
}

function closeOnEscape(event: KeyboardEvent) {
  // A closed menu leaves the key to the form, which may discard on it.
  if (event.key !== 'Escape' || !shown) return;
  open = false;
  event.preventDefault();
  event.stopPropagation();
}

function onkeykeydown(event: KeyboardEvent) {
  closeOnEscape(event);
  if (moves(event, 'key')) return;
  if (event.key === 'ArrowDown' && shown) {
    highlighted = Math.min(highlighted + 1, matches.length - 1);
  } else if (event.key === 'ArrowUp' && shown) {
    highlighted = Math.max(highlighted - 1, 0);
  } else if (event.key === 'Enter') {
    const match = shown ? matches[highlighted] : undefined;
    if (match !== undefined) {
      setKey(match.key, match.ty);
    } else if (shown && canCreate) {
      createKey();
    } else {
      open = false;
      onkeydone();
    }
  } else if (event.key === 'Backspace' && isEmpty(row)) {
    onerase();
  } else {
    return;
  }
  event.preventDefault();
}

function closeOnLeave(event: FocusEvent & { currentTarget: HTMLElement }) {
  // The type of a new key is chosen inside the menu.
  if (!event.currentTarget.contains(event.relatedTarget as Node | null)) open = false;
}

// MARK: Value

/** The value as text, whatever its type. */
const text = $derived(
  row.draft === null && row.source !== null && shape.kind !== 'typed'
    ? metaText(row.source.value)
    : draft.text,
);
/** Why the value does not fit `ty`. An untouched row has no answer. */
const misfit = $derived(
  row.draft !== null && 'ty' in shape
    ? settleMeta({ ...row.draft, ty: shape.ty }, row.source?.mismatched ?? false).value_error
    : null,
);
/** The row's own currency is on offer even when the list lacks it. */
const codes = $derived([...new Set([...currencies.list.map(({ code }) => code), draft.commodity])]);

const account = $derived(accounts.find((known) => known.id === draft.account_id) ?? null);
const accountName = $derived(account?.name ?? '');

function onvaluekeydown(event: KeyboardEvent) {
  if (moves(event, 'value') || event.key !== 'Enter') return;
  oninsert();
  event.preventDefault();
}
</script>

{#snippet textBox(number: boolean)}
  <input
    class={['box', number && 'number']}
    data-testid="meta-value"
    bind:value={() => text, (typed) => edit({ text: typed })}
    onkeydown={onvaluekeydown}
  >
{/snippet}

{#snippet accountBox()}
  <AccountPicker
    {accounts}
    {account}
    bind:text={
      () => row.typed ?? accountName,
      (typed) => ontype(typed === accountName ? null : typed)
    }
    onpick={(picked) => edit({ account_id: picked.id })}
  />
{/snippet}

<div class="row" data-uid={row.uid}>
  <div class="key" data-part="key" onfocusout={closeOnLeave}>
    <input
      class="box"
      data-testid="meta-key"
      bind:value={
        () => key,
        (typed) => {
          edit({ key: normaliseKey(typed) });
          show();
        }
      }
      onfocus={show}
      onkeydown={onkeykeydown}
      maxlength={KEY_MAX}
      placeholder="key"
      role="combobox"
      aria-autocomplete="list"
      aria-expanded={shown}
      aria-controls={`${id}-menu`}
      aria-activedescendant={shown && matches[highlighted] ? `${id}-${highlighted}` : undefined}
    >
    {#if shown}
      <Menu listbox={`${id}-menu`} wide>
        {#each matches as def, i (def.key)}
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
            onmousedown={() => setKey(def.key, def.ty)}
          >
            <span>{def.key}</span>
            <span class="type">{def.ty}</span>
          </li>
        {/each}
        {#if canCreate}
          <li class="create" role="presentation">
            <span role="option" aria-selected="false" tabindex="-1" onmousedown={createKey}>
              + create key "{typedKey}" as
            </span>
            <select bind:value={newType} onkeydown={closeOnEscape} aria-label="type of the new key">
              {#each TYPES as ty (ty)}
                <option value={ty}>{ty}</option>
              {/each}
            </select>
          </li>
        {/if}
      </Menu>
    {/if}
  </div>

  <span class="type">{shape.kind === 'tombstone' ? 'account' : 'ty' in shape ? shape.ty : ''}</span>

  <div class="value" data-part="value">
    {#if shape.kind === 'untyped'}
      <span class="raw">{text}</span>
      <span
        class="note"
        title="this key is not in the registry snapshot; the entry is preserved untouched"
        >raw</span
      >
    {:else if shape.kind === 'mismatched'}
      {@render textBox(false)}
      {#if row.draft !== null && misfit === null}
        <span
          class="note"
          title="saving sends this back as text; the backend parses it into the key's type and clears the flag"
          >↺ repairs on save</span
        >
      {:else}
        <span
          class="bad"
          title={`the stored value is not ${aType(shape.ty)}. ${
            shape.ty === 'account'
              ? 'Only an account id repairs it here, so '
              : 'Fix the value here, or '
          }retype the key with \`borrow-checker meta retype ${key} text\``}
          >⚠ not {aType(shape.ty)}</span
        >
      {/if}
    {:else if shape.kind === 'tombstone'}
      {const frozen = $derived(`⊘ ${text} (deleted)`)}
      <span class="frozen" title={frozen}>{frozen}</span>
      {@render accountBox()}
    {:else if shape.ty === 'boolean'}
      <input
        type="checkbox"
        data-testid="meta-value"
        bind:checked={() => draft.boolean, (checked) => edit({ boolean: checked })}
        onkeydown={onvaluekeydown}
      >
    {:else if shape.ty === 'date'}
      <input
        class="box"
        type="date"
        data-testid="meta-value"
        bind:value={() => text, (typed) => edit({ text: typed })}
        onkeydown={onvaluekeydown}
      >
    {:else if shape.ty === 'account'}
      {#if draft.account_id !== '' && account === null}
        <span class="bad" title="this entry points at an account that is not in the account tree"
          >⚠ unknown account {draft.account_id}</span
        >
      {/if}
      {@render accountBox()}
    {:else if shape.ty === 'amount'}
      {@render textBox(true)}
      <select
        class="commodity"
        bind:value={() => draft.commodity, (commodity) => edit({ commodity })}
      >
        {#each codes as code (code)}
          <option value={code}>{code}</option>
        {/each}
      </select>
    {:else}
      {@render textBox(shape.ty === 'number')}
      {#if shape.ty === 'timestamp' && misfit !== null}
        <span class="bad" title="RFC 3339, e.g. 2026-05-02T09:30:00+10:00">⚠ {misfit}</span>
      {/if}
    {/if}
    {#if reading !== null && reading.key_error !== null}
      <span class="hint">{reading.key_error}</span>
    {/if}
  </div>

  <button type="button" onclick={onremove} aria-label="remove metadata entry">×</button>
</div>

<style lang="scss">
.row {
  display: grid;
  grid-template-columns: 10rem auto minmax(0, 1fr) auto;
  align-items: center;
  gap: var(--bc-space-2);
}

.box {
  min-width: 0;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink);
  background: var(--bc-surface-alt);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1) var(--bc-space-2);
  outline: none;
}

.type {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-mute);
  white-space: nowrap;
}

button {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink-mute);
  background: transparent;
  border: none;
  cursor: pointer;
  padding: 0 var(--bc-space-1);

  &:hover { color: var(--bc-bad); }
}

/* MARK: Key */
.key {
  position: relative;

  .box { width: 100%; }
}

.choice {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--bc-space-2);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink);
  padding: var(--bc-space-1) var(--bc-space-2);
  border-radius: var(--bc-radius-control);
  cursor: pointer;

  &.highlighted { background: var(--bc-surface-accent); }
}

.create {
  display: flex;
  align-items: center;
  gap: var(--bc-space-1);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-accent);
  padding: var(--bc-space-1) var(--bc-space-2);
  border-radius: var(--bc-radius-control);
  cursor: pointer;
  border-top: 1px solid var(--bc-border);
  margin-block-start: var(--bc-space-1);
  padding-block-start: var(--bc-space-2);

  select {
    font-family: var(--bc-font-mono);
    font-size: var(--bc-text-eyebrow);
    color: var(--bc-ink);
    background: var(--bc-surface-alt);
    border: 1px solid var(--bc-border);
    border-radius: var(--bc-radius-control);
  }
}

/* MARK: Value */
.value {
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);
  min-width: 0;

  .box { flex: 1; }

  .number {
    flex: 0 1 10rem;
    text-align: end;
    font-variant-numeric: tabular-nums;
  }
}

.commodity {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink);
  background: var(--bc-surface-alt);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1);
}

.raw,
.frozen {
  min-width: 0;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink-mute);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.raw { flex: 1; }
.frozen { text-decoration: line-through; }

.bad,
.hint,
.note {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-mute);
}

.bad,
.hint {
  min-width: 0;
  overflow-wrap: anywhere;
}

.bad {
  color: var(--bc-bad);
  cursor: help;
}

.note {
  white-space: nowrap;
  cursor: help;
}
</style>
