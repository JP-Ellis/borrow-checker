<script lang="ts">
import {
  type AccountNode,
  call,
  type Posting,
  type Reconciliation,
  type TagInfo,
} from '#lib/api/generated/contract.ts';
import { accountPaths } from '#lib/components/account-path.ts';
import MetaEditor from '#lib/components/MetaEditor.svelte';
import TagPicker from '#lib/components/TagPicker.svelte';
import TagToken from '#lib/components/TagToken.svelte';
import { resource } from '#lib/resource.svelte.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { cannotSave, ghostAmounts } from './draft.ts';
import type { DraftForm } from './form.svelte.ts';
import PostingLine from './PostingLine.svelte';
import StoredPostings from './StoredPostings.svelte';
import { balanceText } from './save-text.ts';

interface Props {
  form: DraftForm;
  /** Every account. */
  nodes: readonly AccountNode[];
  /** Whether the draft differs from what the server worked its blank amounts out from. */
  dirty: boolean;
  /** The postings of a reversal, which follow its original. Only the description and status can change. */
  locked?: readonly Posting[] | null;
  /** The postings a list's filter picks out, by id. None dims nothing. */
  matched?: readonly string[];
  /** The accounts that warnings about the last save name. */
  warned?: ReadonlySet<string | null>;
}

/**
 * The boxes of a transaction, stored or new, and what its legs balance to. It
 * saves nothing. Its parent owns the buttons.
 */
const { form, nodes, dirty, locked = null, matched = [], warned }: Props = $props();

const NEXT_STATUS: Record<Reconciliation, Reconciliation> = {
  Unreconciled: 'Flagged',
  Flagged: 'Reconciled',
  Reconciled: 'Unreconciled',
};

const id = $props.id();
const currencies = useCurrencies();
const accounts = $derived(accountPaths(nodes));
const draft = $derived(form.draft);
const balance = $derived(form.settled.balance);
const off = $derived(
  balance.state === 'unbalanced' || (cannotSave(balance) && balance.state !== 'empty'),
);

const loadedTags = resource(
  () => 'list_tags' as const,
  async (command) => (await call(command)).value,
);
// Each load starts the list afresh.
let known = $derived<readonly TagInfo[]>(loadedTags.value ?? []);
function addTag(tag: TagInfo) {
  known = [...known, tag];
}

function currencyOf(account: string): string | undefined {
  return nodes.find((node) => node.id === account)?.balance?.currency_code;
}

/** Whether the filter leaves out the posting `id`. A leg added here has none. */
function isDimmed(id: string | undefined): boolean {
  return id !== undefined && matched.length > 0 && !matched.includes(id);
}
</script>

<div class="form">
  {#if locked !== null}
    <StoredPostings postings={locked} />
  {:else}
    <div class="postings">
      {#each draft.legs as leg, i (leg.uid)}
        <PostingLine
          {leg}
          reading={form.settled.legs[i]}
          inferred={ghostAmounts(leg, dirty, balance)}
          date={draft.date}
          {accounts}
          {currencyOf}
          defaultCurrency={form.currency}
          tags={{ known, add: addTag }}
          dimmed={isDimmed(leg.source?.id)}
          warned={leg.account !== null && warned?.has(leg.account.id) === true}
          onchange={(change) => form.changeLeg(leg.uid, change)}
          onremove={() => form.removeLeg(leg.uid)}
        />
      {/each}
      <button type="button" class="add" onclick={() => form.addLeg()}>+ posting</button>
    </div>
  {/if}

  <p class={['balance', off && 'off']}>{balanceText(balance, currencies.list)}</p>

  <div class="about">
    <div class="fields">
      <label for={`${id}-description`}>Description</label>
      <div class="value">
        <input
          id={`${id}-description`}
          class="description"
          bind:value={() => draft.description, (description) => form.change({ description })}
          placeholder="description"
        >
      </div>
      <span class="name">Status</span>
      <div class="value">
        <button
          type="button"
          class={['status', draft.reconciliation]}
          title="change the status"
          data-testid="status-pill"
          onclick={() => form.change({ reconciliation: NEXT_STATUS[draft.reconciliation] })}
        >
          <span class="dot"></span>{draft.reconciliation.toLowerCase()}
        </button>
      </div>
      <span class="name">Tags</span>
      <div class="value">
        {#if locked !== null}
          {#each draft.tags as tag (tag.id)}
            <TagToken label={tag.path} />
          {/each}
        {:else}
          <TagPicker
            tags={draft.tags}
            {known}
            onchange={(tags) => form.change({ tags })}
            oncreated={addTag}
            compact
          />
        {/if}
      </div>
      {#if locked === null}
        <span class="name">Fields</span>
        <div class="value">
          <MetaEditor
            rows={draft.metadata}
            onchange={(metadata) => form.change({ metadata })}
            {accounts}
            defaultCommodity={form.currency}
          />
        </div>
      {/if}
    </div>
    <div class="date">
      <label for={`${id}-date`}>Date</label>
      <input
        id={`${id}-date`}
        bind:value={() => draft.date, (date) => form.change({ date })}
        placeholder="YYYY-MM-DD"
        readonly={locked !== null}
      >
    </div>
  </div>
</div>

<style lang="scss">
@use 'mixins/focus';
@use 'field';

.form {
  container: txform / inline-size;
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-5);
}

.postings {
  display: flex;
  flex-direction: column;
}

.add {
  align-self: flex-start;
  margin-inline-start: 40px;
  padding: var(--bc-space-05) var(--bc-space-2);
  border: 1px dashed var(--bc-border);
  border-radius: var(--bc-radius-pill);
  background: transparent;
  color: var(--bc-accent);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  cursor: pointer;
  transition: background var(--bc-duration-fast) var(--bc-ease-out);

  &:hover { background: var(--bc-accent-soft); }
  &:focus-visible { @include focus.focus-ring(2px); }
}

.balance {
  margin: 0;
  /* Ends with the amount column, before the remove buttons. */
  padding: var(--bc-space-2) calc(20px + var(--bc-space-3)) 0 0;
  border-top: 1px dashed var(--bc-border);
  color: var(--bc-good);
  font-size: var(--bc-text-caption);
  text-align: end;
}

.off { color: var(--bc-warn); }

/* MARK: Fields */
.about {
  display: flex;
  gap: var(--bc-space-8);
  align-items: flex-start;
  margin: 0 calc(-1 * var(--bc-space-7));
  padding: var(--bc-space-5) var(--bc-space-7);
  border-top: 1px solid var(--bc-border);
  background: var(--bc-surface-alt);
}

.fields {
  flex: 1;
  display: grid;
  grid-template-columns: auto 1fr;
  gap: var(--bc-space-3) var(--bc-space-4);
  align-items: baseline;
  min-width: 0;
}

.value {
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);
  min-width: 0;
}

label,
.name {
  color: var(--bc-ink-dim);
  font-size: var(--bc-text-eyebrow);
  letter-spacing: 0.06em;
  text-align: end;
  text-transform: uppercase;
}

.description {
  @include field.field;
  flex: 1;
}

.date {
  flex: 0 0 auto;
  display: flex;
  gap: var(--bc-space-2);
  align-items: baseline;
  padding: var(--bc-space-1) var(--bc-space-3);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  background: var(--bc-surface);

  input {
    @include field.field;
    @include field.number;
    width: 11ch;
  }
}

@container txform (max-width: 559px) {
  .about { flex-direction: column-reverse; }
  .add { margin-inline-start: 0; }
}

/* MARK: Status */
.status {
  display: inline-flex;
  align-items: center;
  gap: var(--bc-space-1);
  padding: 1px var(--bc-space-2);
  border: 1px solid transparent;
  border-radius: var(--bc-radius-pill);
  font: inherit;
  font-size: var(--bc-text-eyebrow);
  white-space: nowrap;
  cursor: pointer;

  &:focus-visible { @include focus.focus-ring(2px); }
}

.Unreconciled {
  border-color: var(--bc-border);
  background: none;
  color: var(--bc-ink-dim);
}

.Flagged {
  background: var(--bc-warn-soft);
  color: var(--bc-warn);
}

.Reconciled {
  background: var(--bc-good-soft);
  color: var(--bc-good);
}

.dot {
  width: var(--bc-space-2);
  height: var(--bc-space-2);
  border-radius: 50%;
  background: currentColor;
}
</style>
