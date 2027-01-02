<script lang="ts">
import type {
  AccountRef,
  ReportParam,
  ReportParamSpec,
  TagInfo,
} from '#lib/api/generated/contract.ts';
import TagFilterSelect from '#lib/components/TagFilterSelect.svelte';
import ParamAccount from './ParamAccount.svelte';
import ParamDays from './ParamDays.svelte';
import { effectiveValue, paramText, readParam } from './params.ts';

interface Props {
  /** The parameters, in the order to ask for them. */
  specs: readonly ReportParamSpec[];
  /** The values given. A parameter without one takes its default. */
  values: readonly ReportParam[];
  /** Every account, each named by its full path; empty until they load. */
  accounts: readonly AccountRef[];
  /** Every tag; empty until they load. */
  tags: readonly TagInfo[];
  /** Receives every value given, after one of them changed or was cleared. */
  onchange: (values: ReportParam[]) => void;
}

/** The form of a report's parameters. Each change is given at once. */
const { specs, values, accounts, tags, onchange }: Props = $props();

const id = $props.id();

/** `value` as the address spells it. */
function spelled(value: ReturnType<typeof effectiveValue>): string | null {
  return value === null ? null : paramText(value);
}

/** Gives `text`, as the address spells it, or clears the value with `null`. */
function set(spec: ReportParamSpec, text: string | null) {
  if (text === spelled(effectiveValue(spec, values))) return;
  if (text === null) {
    if (!spec.required && isGiven(spec)) clear(spec);
    return;
  }
  const value = readParam(spec.kind, text);
  if (value !== null) onchange([...others(spec), { key: spec.key, value }]);
}

function isGiven(spec: ReportParamSpec): boolean {
  return values.some(({ key }) => key === spec.key);
}

function others(spec: ReportParamSpec): ReportParam[] {
  return values.filter(({ key }) => key !== spec.key);
}

function clear(spec: ReportParamSpec) {
  onchange(others(spec));
}

function setText(spec: ReportParamSpec, input: HTMLInputElement) {
  if (input.value !== '') {
    set(spec, input.value);
    return;
  }
  // The box shows what takes over, which may be the value it already had.
  input.value = spelled(spec.required ? effectiveValue(spec, values) : spec.default) ?? '';
  set(spec, null);
}
</script>

{#snippet control(spec: ReportParamSpec, box: string, text: string | null)}
  {const { kind, label } = $derived(spec)}
  {const describedby = $derived(text === null && spec.required ? `${box}-missing` : undefined)}
  {#if kind === 'text'}
    <input
      type="text"
      id={box}
      aria-describedby={describedby}
      value={text ?? ''}
      onchange={({ currentTarget }) => setText(spec, currentTarget)}
    >
  {:else if kind === 'date' || kind === 'range'}
    <ParamDays
      id={box}
      labelledby={`${box}-label`}
      {describedby}
      {spec}
      {text}
      onchange={(days) => set(spec, days)}
    />
  {:else if kind === 'boolean'}
    <input
      type="checkbox"
      id={box}
      aria-describedby={describedby}
      indeterminate={text === null}
      bind:checked={() => text === 'true', (checked) => set(spec, `${checked}`)}
    >
  {:else if kind === 'account'}
    <ParamAccount
      id={box}
      {describedby}
      path={text}
      {accounts}
      onchange={(path) => set(spec, path)}
    />
  {:else if kind === 'tag'}
    <TagFilterSelect
      id={box}
      {label}
      {describedby}
      selected={text === null
        ? null
        : (tags.find(({ path }) => path === text) ?? { id: text, path: text })}
      known={tags}
      required={spec.required || spec.default !== null}
      onchange={(tag) => set(spec, tag?.path ?? null)}
    />
  {:else}
    <select
      id={box}
      aria-describedby={describedby}
      bind:value={() => text, (choice) => set(spec, choice)}
    >
      {#if text === null || (!spec.required && spec.default === null)}
        <option value={null}>none</option>
      {/if}
      {#each kind.choice as { value, label: shown }, i (i)}
        <option {value}>{shown}</option>
      {/each}
      {#if text !== null && !kind.choice.some(({ value }) => value === text)}
        <option value={text}>{text}</option>
      {/if}
    </select>
  {/if}
{/snippet}

{#if specs.length > 0}
  <fieldset aria-label="report parameters">
    <!-- No rule keeps a plugin from giving a key twice. -->
    {#each specs as spec, i (`${i} ${spec.key}`)}
      {const box = $derived(`${id}-${i}`)}
      {const text = $derived(spelled(effectiveValue(spec, values)))}
      <div class="param">
        <div class="head">
          <label id={`${box}-label`} for={box}>{spec.label}</label>
          {#if text === null}
            {#if spec.required}
              <span class="missing" id={`${box}-missing`}>needs a value</span>
            {/if}
          {:else if !isGiven(spec)}
            <span class="default">default</span>
          {:else if !spec.required || spec.default !== null}
            <button
              type="button"
              aria-label={`${spec.default === null ? 'clear' : 'use default for'} ${spec.label}`}
              onclick={() => clear(spec)}
            >
              {spec.default === null ? 'clear' : 'use default'}
            </button>
          {/if}
        </div>
        {@render control(spec, box, text)}
      </div>
    {/each}
  </fieldset>
{/if}

<style lang="scss">
@use 'mixins/focus';

fieldset {
  display: flex;
  flex-wrap: wrap;
  gap: var(--bc-space-3) var(--bc-space-5);
  min-width: 0;
  border: none;
}

.param {
  flex: 0 1 20rem;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
}

.head {
  display: flex;
  align-items: baseline;
  gap: var(--bc-space-2);
  font-size: var(--bc-text-caption);
}

label {
  min-width: 0;
  overflow-wrap: anywhere;
  color: var(--bc-ink-soft);
}

.default,
.missing { white-space: nowrap; }
.default { color: var(--bc-ink-mute); }
.missing { color: var(--bc-warn); }

button {
  border: none;
  background: none;
  color: var(--bc-accent);
  white-space: nowrap;
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring(1px); }
}

input[type='checkbox'] { align-self: start; }

input[type='text'],
select {
  width: 100%;
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1) var(--bc-space-2);
  background: var(--bc-bg);
  color: var(--bc-ink);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);

  &:focus-visible { @include focus.focus-ring(1px); }
}
</style>
