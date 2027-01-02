<script lang="ts">
import type { IsoDate, ReportParamSpec } from '#lib/api/generated/contract.ts';
import DateField from '#lib/components/DateField.svelte';
import { stepWindow } from '#lib/wasm.ts';
import { paramText, readParam } from './params.ts';

interface Props {
  /** The `id` of the first box. */
  id: string;
  /** The `id` of the parameter's label, which names the two boxes of a range. */
  labelledby: string;
  /** The `id` of a remark on the parameter. */
  describedby?: string | undefined;
  /** A parameter of kind `date` or `range`. */
  spec: ReportParamSpec;
  /** The value in effect, as the address spells it. */
  text: string | null;
  /** Receives the days as the address spells them, or `null` to clear them. */
  onchange: (text: string | null) => void;
}

/**
 * The box of a date, or the two of a range, which shows its last day where the
 * address has the day after it. A day picked in the calendar is given at once. A
 * typed one is given on Enter and when the focus leaves, because a date box
 * reports each digit of a typed year.
 */
const { id, labelledby, describedby, spec, text, onchange }: Props = $props();

const DAILY = { type: 'daily' } as const;
const NAMES = ['first day', 'last day'];

/** Unlike `spec`, it stays the same when the form loads its parameters again. */
const kind = $derived(spec.kind);

function read(spelled: string | null): (IsoDate | null)[] {
  const value = spelled === null ? null : readParam(kind, spelled);
  if (value !== null && 'range' in value) {
    return [value.range.from, stepWindow(DAILY, value.range.until, false)];
  }
  if (kind === 'range') return [null, null];
  return [value && spelled];
}

/** What the boxes hold. It starts again when the value in effect changes. */
let days = $derived(read(text));
/** Whether the boxes are as the user left them. */
let settled = $state(true);

/** Whether the user is typing, when a box reports a day that is not whole yet. */
let typing = false;

/** Whether the boxes differ from the value in effect. */
const edited = $derived(days.join() !== read(text).join());
const problem = $derived.by(() => {
  const [first, last] = days;
  if (kind !== 'range' || (!first && !last)) return null;
  if (!first || !last) return 'fill in both days';
  const until = stepWindow(DAILY, last, true);
  // The calendar ends here.
  if (until === last) return 'the last day is too late';
  if (first === until && !edited) return 'the range covers no days';
  return last < first ? 'the last day is before the first' : null;
});
const message = $derived.by(() => {
  if (!settled || problem === null) return null;
  return edited && text !== null ? `${problem}; the report still uses the earlier days` : problem;
});
const descriptions = $derived(
  [message !== null && `${id}-problem`, describedby].filter(Boolean).join(' ') || undefined,
);

const group = $derived(kind === 'range' ? { role: 'group', 'aria-labelledby': labelledby } : {});

function edit(index: number, day: IsoDate | null) {
  days = days.with(index, day);
  settled = false;
  if (!typing && problem === null) settle();
}

/** Gives the days unless there is a problem with them. */
function settle() {
  settled = true;
  if (problem !== null) return;
  const [first, last] = days;
  if (!first) {
    const cleared = !spec.required;
    days = read(cleared ? spec.default && paramText(spec.default) : text);
    if (cleared) onchange(null);
  } else {
    onchange(last ? `${first}..${stepWindow(DAILY, last, true)}` : first);
  }
}

function onkeydown({ key }: KeyboardEvent) {
  typing = key !== 'Enter';
  if (!typing) settle();
}

// A press on the box may open its calendar, which sends the page no keys.
function onpointerdown() {
  typing = false;
}

function onfocusout(event: FocusEvent & { currentTarget: HTMLElement }) {
  if (!event.currentTarget.contains(event.relatedTarget as Node | null)) settle();
}
</script>

<!-- It handles the keys of the boxes inside it. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="days" {...group} {onkeydown} {onpointerdown} {onfocusout}>
  {#each days as day, i (i)}
    <div>
      <DateField
        id={i === 0 ? id : undefined}
        label={days.length === 1 ? spec.label : `${spec.label}, ${NAMES[i]}`}
        value={day}
        onchange={(changed) => edit(i, changed)}
        outlined
        invalid={message !== null}
        describedby={descriptions}
      />
      {#if days.length > 1}
        <span aria-hidden="true">{NAMES[i]}</span>
      {/if}
    </div>
  {/each}
</div>
{#if message !== null}
  <p id={`${id}-problem`} role="alert">{message}</p>
{/if}

<style lang="scss">
.days {
  display: flex;
  flex-wrap: wrap;
  gap: var(--bc-space-2);
}

.days > div {
  display: flex;
  flex-direction: column;
}

span {
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-mute);
}

p {
  font-size: var(--bc-text-caption);
  color: var(--bc-bad);
}
</style>
