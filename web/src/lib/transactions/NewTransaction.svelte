<script lang="ts">
import { onMount, tick, untrack } from 'svelte';
import type { AccountNode, AccountRef } from '#lib/api/generated/contract.ts';
import { accountPaths } from '#lib/components/account-path.ts';
import { today } from '#lib/period.ts';
import { NewEditor } from './create.svelte.ts';
import { newDraft } from './draft.ts';
import type { Saved } from './editor.svelte.ts';
import { isTyping } from './keys.ts';
import TransactionForm from './TransactionForm.svelte';

interface Props {
  /** The account of the first leg, if any. */
  account: AccountRef | null;
  /** Every account. */
  nodes: readonly AccountNode[];
  /** Runs once the transaction is stored and the pages have been told to reload. */
  onsaved: (saved: Saved) => void;
  /** Runs when the user gives the draft up. */
  onclose: () => void;
  /** Whether a save is under way, when closing would lose the draft of one that fails. */
  saving?: boolean;
}

/**
 * The form of a transaction that is not stored yet, dated today. Escape closes
 * it, and Ctrl+S outside its boxes saves. Its parent closes it after a save.
 */
let { account, nodes, onsaved, onclose, saving = $bindable(false) }: Props = $props();

const editor = untrack(() => {
  const path = accountPaths(nodes).find(({ id }) => id === account?.id);
  const currency = nodes.find(({ id }) => id === account?.id)?.balance?.currency_code ?? '';
  return new NewEditor(newDraft(path ?? account, currency, today()), (saved) => onsaved(saved));
});
$effect(() => {
  saving = editor.saving;
});

let panel: HTMLElement;

// Its first empty box.
onMount(() => focus(account === null ? 'account-input' : 'posting-amount'));

/** Focuses the first box with the test id `box`. */
export function focus(box = 'account-input') {
  panel.querySelector<HTMLElement>(`[data-testid="${box}"]`)?.focus();
}

async function save() {
  if (editor.saving) return;
  const before = document.activeElement;
  // The form is inert during the save, and the panel keeps the keys.
  const saved = editor.save();
  if (editor.saving) panel.focus();
  if (await saved) return;
  await tick();
  const { activeElement } = document;
  // The user has not gone to work elsewhere.
  const idle = activeElement === panel || activeElement === document.body;
  if (idle && before instanceof HTMLElement) before.focus();
}

function onkeydown(event: KeyboardEvent) {
  // An open menu in a box has taken the key already.
  if (event.defaultPrevented) return;
  if (event.key === 'Escape') {
    if (!editor.saving) onclose();
  } else if (
    (event.ctrlKey || event.metaKey) &&
    event.key.toLowerCase() === 's' &&
    !isTyping(event)
  ) {
    void save();
  } else {
    return;
  }
  event.preventDefault();
}
</script>

<!-- A click on its text focuses it, so the keys reach it. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  bind:this={panel}
  class="panel"
  aria-label="new transaction"
  aria-busy={editor.saving}
  tabindex="-1"
  {onkeydown}
>
  <!-- What the user typed during a save would be in neither the transaction nor a draft. -->
  <div class="form" inert={editor.saving}>
    <TransactionForm form={editor.form} {nodes} dirty />
  </div>
  <div class="save">
    <p aria-live="polite" class={[editor.error !== undefined && 'failure']}>
      {editor.saving ? 'saving…' : (editor.error ?? 'new transaction')}
    </p>
    <button
      type="button"
      aria-label="discard changes"
      disabled={editor.saving}
      onclick={() => onclose()}
    >
      Discard
    </button>
    <button
      type="button"
      aria-label="save transaction"
      disabled={editor.form.blocked}
      onclick={save}
    >
      Save
    </button>
  </div>
</section>

<style lang="scss">
@use 'panel';

.panel { @include panel.panel; }
.form[inert] { opacity: 0.6; }
.save { @include panel.save-bar; }
button { @include panel.button; }
</style>
