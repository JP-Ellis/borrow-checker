<script lang="ts">
import { tick } from 'svelte';
import type { AccountRef } from '#lib/api/generated/contract.ts';
import MetaEditorRow from './MetaEditorRow.svelte';
import { insertBlank, type MetaRow, moveRow } from './meta-rows.ts';

interface Props {
  rows: readonly MetaRow[];
  /** Receives the whole list after each change. Rows that did not change are the same objects. */
  onchange: (rows: MetaRow[]) => void;
  /** The accounts on offer to a row whose value is one. */
  accounts: readonly AccountRef[];
  /** The currency a new amount starts in. */
  defaultCommodity: string;
}

/**
 * Typed key and value rows, in the order they are saved. A key can repeat. No
 * row blocks a save: `emitRows` leaves out one with no value or a key the
 * server would refuse, and saves a value that does not fit its type as text.
 */
const { rows, onchange, accounts, defaultCommodity }: Props = $props();

let editor: HTMLElement;

function withTyped({ typed: _, ...row }: MetaRow, typed: string | null): MetaRow {
  return typed === null ? row : { ...row, typed };
}

/** Focuses a row's key or value once the row has rendered. */
async function focus(uid: number, part: 'key' | 'value') {
  await tick();
  editor.querySelector<HTMLElement>(`[data-uid="${uid}"] [data-part="${part}"] input`)?.focus();
}

function insert(below?: number) {
  const added = insertBlank(rows, defaultCommodity, below);
  onchange(added.rows);
  void focus(added.uid, 'key');
}

function move(uid: number, up: boolean, part: 'key' | 'value') {
  const moved = moveRow(rows, uid, up);
  if (moved === null) return;
  onchange(moved);
  void focus(uid, part);
}

function remove(uid: number) {
  onchange(rows.filter((row) => row.uid !== uid));
}
</script>

<div class="editor" bind:this={editor}>
  {#each rows as row, i (row.uid)}
    <MetaEditorRow
      {row}
      {accounts}
      {defaultCommodity}
      onedit={(draft) => onchange(rows.with(i, { uid: row.uid, source: row.source, draft }))}
      ontype={(typed) => onchange(rows.with(i, withTyped(row, typed)))}
      onremove={() => remove(row.uid)}
      onerase={() => {
        const above = rows[i - 1];
        remove(row.uid);
        if (above !== undefined) void focus(above.uid, 'value');
      }}
      onmove={(up, part) => move(row.uid, up, part)}
      oninsert={() => insert(row.uid)}
      onkeydone={() => void focus(row.uid, 'value')}
    />
  {/each}
  <button type="button" data-testid="meta-add" onclick={() => insert()}>+ field</button>
</div>

<style lang="scss">
.editor {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
  width: 100%;
}

button {
  align-self: flex-start;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-accent);
  background: transparent;
  border: none;
  cursor: pointer;
  padding: 0;
}
</style>
