<script lang="ts">
import { untrack } from 'svelte';
import { type AccountNode, call, type TagInfo } from '#lib/api/generated/contract.ts';
import { accountPaths } from '#lib/components/account-path.ts';
import { today } from '#lib/period.ts';
import type { Loaded } from '#lib/requests.svelte.ts';
import { useSettings } from '#lib/stores/settings.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { defaultIntentFor } from '#lib/wasm.ts';
import BudgetForm from './BudgetForm.svelte';
import { draftOf, readDraft } from './revision-draft.ts';
import type { BudgetWrite } from './write.svelte.ts';

interface Props {
  accounts: Loaded<AccountNode[]>;
  /** Every tag; empty until they load. */
  tags: readonly TagInfo[];
  write: BudgetWrite;
  /** Runs once the budget exists, or when the user gives up. */
  onclose: () => void;
}

/** Creates a budget on an account, in force from today. */
const { accounts, tags, write, onclose }: Props = $props();

const settings = useSettings();
const toasts = useToasts();

let account = $state('');
let draft = $state.raw(
  untrack(() =>
    draftOf(null, today(), {
      currency: settings.info.display_commodity,
      intent: 'goal',
      period: settings.periodDefaults,
    }),
  ),
);
let problem = $state<string>();
const saving = $derived(write.running !== null);

const NONE_CHOSEN = 'Please select an account';

function choose(id: string) {
  account = id;
  problem = undefined;
  const type = accounts.value?.find((node) => node.id === id)?.account_type;
  if (type !== undefined) draft = { ...draft, intent: defaultIntentFor(type) };
}

function create() {
  // The form may have stayed open past midnight.
  const read = readDraft({ ...draft, effective: today() });
  problem = account === '' ? NONE_CHOSEN : 'problem' in read ? read.problem : undefined;
  if (problem !== undefined || 'problem' in read) return;
  const args = { account_id: account, ...read.content };
  void write.run(
    'form',
    'create the budget',
    () => call('create_budget', args),
    ({ warnings }) => {
      if (warnings.length > 0) {
        const lines = warnings.map(({ message }) => message);
        toasts.pushSticky('warn', ['Budget created with warnings', ...lines].join('\n'));
      }
      onclose();
    },
  );
}
</script>

<BudgetForm
  label="new budget"
  title="New budget"
  {draft}
  original={{ type: 'monthly' }}
  {tags}
  onchange={(next) => {
    draft = next;
    problem = undefined;
  }}
  problem={problem ?? write.errorAt('form')}
  submit="Create"
  {saving}
  onsubmit={create}
  oncancel={onclose}
>
  {#snippet top()}
    <label class="row">
      <span class="label">Account</span>
      <select disabled={saving || accounts.value === undefined} bind:value={() => account, choose}>
        {#if accounts.value !== undefined}
          <option value="">— select account —</option>
          {#each accountPaths(accounts.value) as { id, name } (id)}
            <option value={id}>{name}</option>
          {/each}
        {:else}
          <option value="">{accounts.error ? 'unavailable' : 'Loading…'}</option>
        {/if}
      </select>
    </label>
    {#if accounts.error}
      <p role="alert">Error loading accounts: {accounts.error.message}</p>
    {/if}
  {/snippet}
</BudgetForm>

<style lang="scss">
@use 'form';

.row { @include form.row; }
.label { @include form.label; }
select { @include form.box; }

p {
  @include form.note;
  color: var(--bc-bad);
}
</style>
