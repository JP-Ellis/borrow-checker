<script lang="ts">
import type { BudgetRevisionView } from '#lib/api/generated/contract.ts';
import StatusPill from '#lib/components/StatusPill.svelte';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { moneyText, ROLLOVER_LABELS } from './text.ts';

interface Props {
  revision: BudgetRevisionView;
  /** Whether the form below amends it. */
  selected: boolean;
  onselect: () => void;
  /**
   * Takes the button pressed. Leave it out for a revision that cannot go: a
   * budget keeps at least one.
   */
  onremove?: ((button: HTMLButtonElement) => void) | undefined;
  /** Whether a write is running. */
  disabled?: boolean;
}

/** One revision: when it governs, what it sets, and how much of the window it covers. */
const { revision, selected, onselect, onremove, disabled = false }: Props = $props();

const currencies = useCurrencies();
const target = $derived(revision.target && moneyText(revision.target, currencies.list));
const cover = $derived.by((): 'not in window' | 'governing' | 'partial' => {
  if (revision.window_overlap === null) return 'not in window';
  return revision.window_overlap.covers_full_window ? 'governing' : 'partial';
});
const summary = $derived(
  [
    revision.intent,
    target ?? 'tracking',
    revision.period_label,
    ROLLOVER_LABELS[revision.rollover],
  ].join(' · '),
);
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<!-- biome-ignore lint/a11y/noStaticElementInteractions: the button in it does the same -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: the button in it takes the keys -->
<div
  class={['card', revision.window_overlap !== null && 'active', selected && 'selected']}
  data-testid="revision-row"
  aria-current={selected ? 'true' : undefined}
  onclick={onselect}
>
  <div class="head">
    <!-- The card takes the click. -->
    <button type="button" class="dates">
      from {revision.effective_from}{revision.reign_end === null
        ? ''
        : ` · until ${revision.reign_end}`}
    </button>
    <span class={['badge', cover]}>{cover}</span>
    {#if onremove !== undefined}
      <button
        type="button"
        class="remove"
        aria-label={`remove the revision from ${revision.effective_from}`}
        {disabled}
        onclick={(event) => {
          event.stopPropagation();
          onremove(event.currentTarget);
        }}
      >
        ×
      </button>
    {/if}
  </div>
  <div class="summary">{summary}</div>
  {#if revision.target_expr !== null && target !== null}
    <div class="formula">ƒ {revision.target_expr} = {target}</div>
  {/if}
  {#if revision.sign_flip}
    <StatusPill label="sign flip" tone="warn" />
  {/if}
</div>

<style lang="scss">
@use 'mixins/focus';
@use 'form';

.card {
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-card);
  padding: var(--bc-space-2);
  cursor: pointer;
}

.active,
.selected {
  border-color: var(--bc-accent);
  background: var(--bc-surface-accent);
}

/* It thickens the border without moving what is inside. */
.selected { box-shadow: inset 0 0 0 1px var(--bc-accent); }

.head {
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);
}

button {
  padding: 0;
  border: 0;
  background: none;
  font: inherit;
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring(1px); }
}

.dates {
  flex: 1;
  text-align: left;
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-soft);
}

.badge { @include form.badge; flex-shrink: 0; }

.governing {
  border-color: var(--bc-accent);
  background: var(--bc-accent);
  color: var(--bc-bg);
}

.partial {
  border-color: var(--bc-warn);
  background: var(--bc-warn);
  color: var(--bc-bg);
}

.remove {
  color: var(--bc-ink-mute);

  &:hover:not(:disabled) { color: var(--bc-bad); }
  &:disabled { opacity: 0.6; cursor: default; }
}

.summary {
  margin-top: var(--bc-space-1);
  font-size: var(--bc-text-body);
}

.formula {
  margin-top: var(--bc-space-1);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-soft);
}
</style>
