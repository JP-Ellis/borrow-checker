<script lang="ts">
import { tick } from 'svelte';
import type { IsoDate } from '#lib/api/generated/contract.ts';
import { isIsoDate } from '#lib/period.ts';

interface Props {
  label: string;
  /** The input's `id`, for a visible label beside it. */
  id?: string | undefined;
  value: IsoDate | null;
  /** Receives a whole date, or `null` when the box is emptied. */
  onchange: (date: IsoDate | null) => void;
  /** Whether the edge always shows, as in a form. */
  outlined?: boolean;
  invalid?: boolean;
  /** The `id` of a message about the value. */
  describedby?: string | undefined;
}

/** A date box. A date left half typed, or one refused, goes back on blur. */
const {
  label,
  id,
  value,
  onchange,
  outlined = false,
  invalid = false,
  describedby,
}: Props = $props();

async function change({ currentTarget: input }: { currentTarget: HTMLInputElement }) {
  // A half-typed date also reads as empty, and must not clear the stored one.
  if (input.validity.badInput) return;
  if (input.value !== '') {
    if (isIsoDate(input.value)) onchange(input.value);
    return;
  }
  onchange(null);
  await tick();
  // The caller may refuse to clear the date, or put another in its place.
  input.value = value ?? '';
}
</script>

<input
  type="date"
  {id}
  class={{ outlined }}
  aria-invalid={invalid}
  aria-describedby={describedby}
  aria-label={label}
  value={value ?? ''}
  onchange={change}
  onblur={({ currentTarget: input }) => {
    if (input.validity.badInput || input.value !== (value ?? '')) input.value = value ?? '';
  }}
>

<style lang="scss">
@use 'mixins/field';

input {
  @include field.field;
  width: 15ch;

  /* The padding and the calendar icon need the rest at phone width. */
  &.outlined { width: 17ch; }
  &.outlined:not(:focus) { border-color: var(--bc-border); }
}
</style>
