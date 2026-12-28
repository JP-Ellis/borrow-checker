<script lang="ts">
import Chip from '#lib/components/Chip.svelte';
import ChipRow from '#lib/components/ChipRow.svelte';

interface Props {
  /** The first is the default. */
  codes: readonly string[];
  /** The code of every commodity on offer. */
  known: readonly string[];
  onchange: (codes: string[]) => void;
}

/** The commodities an account may hold. A press on one makes it the default. */
const { codes, known, onchange }: Props = $props();
</script>

<ChipRow>
  {#each codes as code, i (code)}
    <Chip
      variant={i === 0 ? 'accent' : 'filled'}
      remove={{
        label: `Remove ${code}`,
        run: () => onchange(codes.filter((other) => other !== code)),
      }}
    >
      <button
        type="button"
        title={i === 0 ? 'default commodity' : 'make default'}
        disabled={i === 0}
        onclick={() => onchange([code, ...codes.filter((other) => other !== code)])}
      >
        {code}
      </button>
    </Chip>
  {/each}
  <select
    aria-label="add commodity"
    onchange={({ currentTarget: select }) => {
      const { value } = select;
      select.value = '';
      if (value !== '') onchange([...codes, value]);
    }}
  >
    <option value="">+</option>
    {#each known.filter((code) => !codes.includes(code)) as code (code)}
      <option value={code}>{code}</option>
    {/each}
  </select>
</ChipRow>

<style lang="scss">
@use 'accounts';
@use 'mixins/focus';

select { @include accounts.field; }

button {
  font: inherit;
  color: inherit;
  background: none;
  border: none;
  padding: 0;
  cursor: pointer;

  &:disabled { cursor: default; }
  &:focus-visible { @include focus.focus-ring(2px); }
}
</style>
