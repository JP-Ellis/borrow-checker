<script lang="ts">
import type { IsoDate } from '#lib/api/generated/contract.ts';
import { isIsoDate } from '#lib/period.ts';

interface Props {
  label: string;
  value: IsoDate | null;
  /** Receives a whole date, or `null` when the box is emptied. */
  onchange: (date: IsoDate | null) => void;
}

/** A date box. A date left half typed, or one refused, goes back on blur. */
const { label, value, onchange }: Props = $props();

function change({ currentTarget: input }: { currentTarget: HTMLInputElement }) {
  // A half-typed date also reads as empty, and must not clear the stored one.
  if (input.validity.badInput) return;
  if (input.value === '') onchange(null);
  else if (isIsoDate(input.value)) onchange(input.value);
}
</script>

<input
  type="date"
  aria-label={label}
  value={value ?? ''}
  onchange={change}
  onblur={({ currentTarget: input }) => {
    if (input.validity.badInput || input.value !== (value ?? '')) input.value = value ?? '';
  }}
>

<style lang="scss">
@use 'accounts';

input {
  @include accounts.field;
  width: 15ch;
}
</style>
