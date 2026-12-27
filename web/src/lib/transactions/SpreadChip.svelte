<script lang="ts">
import { tick } from 'svelte';
import type { IsoDate } from '#lib/api/generated/contract.ts';
import Chip from '#lib/components/Chip.svelte';
import { isIsoDate } from '#lib/period.ts';
import { defaultSpread, spreadLabel } from '#lib/wasm.ts';
import { type DraftLeg, spreadProblem } from './draft.ts';

interface Props {
  leg: DraftLeg;
  /** The transaction's date as typed, which a new spread starts on. */
  date: string;
  onchange: (spread: Pick<DraftLeg, 'spreadFrom' | 'spreadUntil'>) => void;
}

/**
 * The days a leg is spread over as a chip, which opens into an editor. The
 * editor stays open while its text is no spread.
 */
const { leg, date, onchange }: Props = $props();

const from = $derived(leg.spreadFrom.trim());
const until = $derived(leg.spreadUntil.trim());
const spread = $derived(from !== '' || until !== '');
const problem = $derived(spreadProblem(leg));
const label = $derived(
  isIsoDate(from) && isIsoDate(until)
    ? spreadLabel(from as IsoDate, until as IsoDate, date)
    : `${from || '…'} ⤳ ${until || '…'}`,
);

let editing = $state(false);
let first = $state<HTMLInputElement>();

async function start() {
  if (!spread) {
    const { from = '', until = '' } = defaultSpread(date) ?? {};
    onchange({ spreadFrom: from, spreadUntil: until });
  }
  editing = true;
  await tick();
  first?.focus();
}

function clear() {
  onchange({ spreadFrom: '', spreadUntil: '' });
  editing = false;
}

function onkeydown(event: KeyboardEvent) {
  // The form would discard on it.
  if (event.key === 'Escape') event.stopPropagation();
  const enter = event.key === 'Enter' && event.target instanceof HTMLInputElement;
  if (enter || event.key === 'Escape') editing = false;
}

function onfocusout(event: FocusEvent & { currentTarget: HTMLElement }) {
  if (!event.currentTarget.contains(event.relatedTarget as Node | null)) editing = false;
}
</script>

{#if editing || problem !== null}
  <!-- It handles the keys of the controls inside it. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="editor"
    data-testid="posting-spread-editor"
    onfocusin={() => {
      editing = true;
    }}
    {onfocusout}
    {onkeydown}
  >
    <span>from</span>
    <input
      bind:this={first}
      bind:value={
        () => leg.spreadFrom,
        (spreadFrom) => onchange({ spreadFrom, spreadUntil: leg.spreadUntil })
      }
      placeholder="YYYY-MM-DD"
      aria-label="first day of the spread"
      aria-invalid={problem !== null}
    >
    <span>↳</span>
    <input
      bind:value={
        () => leg.spreadUntil,
        (spreadUntil) => onchange({ spreadFrom: leg.spreadFrom, spreadUntil })
      }
      placeholder="YYYY-MM-DD"
      aria-label="last day of the spread"
      aria-invalid={problem !== null}
    >
    <button type="button" class="clear" aria-label="clear spread" onclick={clear}>×</button>
  </div>
  {#if problem !== null}
    <span class="problem">{problem}</span>
  {/if}
{:else if spread}
  <Chip variant="accent" remove={{ label: 'clear spread', run: clear }}>
    <button type="button" class="text" onclick={start}>{label}</button>
  </Chip>
{:else}
  <button type="button" class="tool" onclick={start}>↳ spread</button>
{/if}

<style lang="scss">
@use 'chip-editor';

.editor { @include chip-editor.editor; }
.text { @include chip-editor.text; }
.tool { @include chip-editor.tool; }
.clear { @include chip-editor.clear; }

input {
  @include chip-editor.input;
  width: 10ch;
}

.problem {
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-warn);
}
</style>
