<script lang="ts">
import { untrack } from 'svelte';
import {
  type BudgetIntent,
  type BudgetRevisionView,
  call,
  type Reply,
  type TagInfo,
} from '#lib/api/generated/contract.ts';
import { isIsoDate, today } from '#lib/period.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useSettings } from '#lib/stores/settings.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';
import BudgetForm from './BudgetForm.svelte';
import { draftOf, patchBetween, readDraft } from './revision-draft.ts';
import type { BudgetWrite } from './write.svelte.ts';

interface Props {
  budgetId: string;
  /** The revision to amend, or `null` to add one. */
  revision: BudgetRevisionView | null;
  /** The revision that a new one copies, all but its date. */
  seed?: BudgetRevisionView | null;
  /** The intent of a new revision that copies none. */
  defaultIntent: BudgetIntent;
  /** Every tag; empty until they load. */
  tags: readonly TagInfo[];
  /** Whether the stored revision is no longer `revision`. */
  stale?: boolean;
  write: BudgetWrite;
  /** Runs once the user is done with the form, whether or not it saved. */
  onclose: () => void;
}

/** Adds or amends one revision of a budget. Mount one per edit. */
const {
  budgetId,
  revision,
  seed = null,
  defaultIntent,
  tags,
  stale = false,
  write,
  onclose,
}: Props = $props();

const settings = useSettings();
const writes = useWriteEpoch();

const base = untrack(() => revision ?? seed);
const opened = untrack(() =>
  draftOf(base, revision?.effective_from ?? today(), {
    currency: settings.info.display_commodity,
    intent: defaultIntent,
    period: settings.periodDefaults,
  }),
);
let draft = $state.raw(opened);
let problem = $state<string>();
/** What the server said about the revision once it stored it. */
let warnings = $state.raw<readonly string[]>([]);
const stored = $derived(warnings.length > 0);

// MARK: Date

/** Whether the date moves to the nearest period boundary. */
let snap = $state(false);
const snapped = resource(
  () =>
    snap && !stored && isIsoDate(draft.effective)
      ? {
          args: {
            budget_id: budgetId,
            date: draft.effective,
            exclude_revision_id: revision?.id ?? null,
          },
          writes: writes.value,
        }
      : undefined,
  async ({ args }) => (await call('resolve_effective_date', args)).value,
);
const boundary = $derived(snapped.busy || snapped.error ? undefined : snapped.value);
const hint = $derived.by(() => {
  if (!snap || stored) return undefined;
  if (!isIsoDate(draft.effective)) return 'enter a valid date (YYYY-MM-DD)';
  if (snapped.error) return `snap error: ${snapped.error.message}`;
  return boundary === undefined ? 'finding the boundary…' : `stores ${boundary}`;
});

// MARK: Save

const STALE =
  'This revision changed since you opened it. ' +
  'What you typed is still here. Copy what you need, then cancel and open it again.';

function save() {
  if (stored) {
    onclose();
    return;
  }
  const read = readDraft(snap ? { ...draft, effective: boundary ?? '' } : draft);
  if ('problem' in read) {
    problem = read.problem;
    return;
  }
  const { content } = read;
  const before = readDraft(opened);
  const patch =
    revision !== null && 'content' in before ? patchBetween(before.content, content) : null;
  if (patch !== null && Object.keys(patch).length === 0) {
    onclose();
    return;
  }
  void write.run(
    'form',
    'save the revision',
    (): Promise<Reply<unknown>> =>
      patch !== null && revision !== null
        ? call('amend_budget', { budget_id: budgetId, as_of: revision.effective_from, patch })
        : call('revise_budget', {
            budget_id: budgetId,
            revision_id: revision?.id ?? null,
            ...content,
          }),
    (reply) => {
      warnings = reply.warnings.map(({ message }) => message);
      if (warnings.length === 0) onclose();
    },
  );
}
</script>

<BudgetForm
  label="revision form"
  title={revision === null ? 'Add revision' : `Amend revision from ${revision.effective_from}`}
  {draft}
  original={base?.period ?? { type: 'monthly' }}
  {tags}
  onchange={(next) => {
    draft = next;
    problem = undefined;
  }}
  {stored}
  {warnings}
  problem={stale ? STALE : (problem ?? write.errorAt('form'))}
  submit="Save"
  saving={write.running === 'form'}
  blocked={stale || write.running !== null || (snap && boundary === undefined)}
  onsubmit={save}
  oncancel={onclose}
>
  {#snippet top()}
    {const locked = $derived(stored || write.running === 'form')}
    <label class="row">
      <span class="label">Effective</span>
      <input
        type="date"
        disabled={locked}
        value={draft.effective}
        oninput={({ currentTarget: { value } }) => {
          draft = { ...draft, effective: value };
          problem = undefined;
        }}
      >
    </label>
    <div class="row">
      <span class="label">Date mode</span>
      <div class="modes">
        <button type="button" aria-pressed={!snap} disabled={locked} onclick={() => (snap = false)}>
          Exact
        </button>
        <button type="button" aria-pressed={snap} disabled={locked} onclick={() => (snap = true)}>
          Snap to boundary
        </button>
      </div>
    </div>
    {#if hint !== undefined}
      <p class={{ bad: snapped.error !== undefined }} role="status">{hint}</p>
    {/if}
  {/snippet}
</BudgetForm>

<style lang="scss">
@use 'mixins/focus';
@use 'form';

.row { @include form.row; }
.label { @include form.label; }
input { @include form.box; }

.modes {
  display: flex;
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  overflow: hidden;
}

button {
  padding: var(--bc-space-1) var(--bc-space-3);
  border: 0;
  background: transparent;
  color: var(--bc-ink-soft);
  font-size: var(--bc-text-caption);
  cursor: pointer;

  &[aria-pressed='true'] {
    background: var(--bc-accent);
    color: var(--bc-bg);
  }

  &:focus-visible { @include focus.focus-ring(-2px); }
}

p {
  @include form.note;
  color: var(--bc-ink-mute);
}

.bad { color: var(--bc-bad); }
</style>
