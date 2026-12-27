<script lang="ts">
import type { ImportPreview } from '#lib/api/generated/contract.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { CURRENCIES_HREF } from './links.ts';
import { accountCreateCommand, failedSources, legsSkipped, otherCauses } from './model.ts';

interface Props {
  preview: ImportPreview;
  busy: boolean;
  onrepreview: () => void;
}

/** Why rows or legs would be left out, with how to fix each. */
const { preview, busy, onrepreview }: Props = $props();

const toasts = useToasts();
const files = $derived(failedSources(preview.sources));
const accounts = $derived(preview.unresolved_accounts);
const commodities = $derived(preview.unresolved_commodities);
const others = $derived(otherCauses(preview.skips_by_cause));

async function copy(command: string) {
  try {
    await navigator.clipboard.writeText(command);
  } catch {
    toasts.push('error', 'Could not copy. Select the command and copy it by hand.');
    return;
  }
  toasts.push('success', 'Command copied.');
}
</script>

{#if files.length + accounts.length + commodities.length + others.length > 0}
  <section aria-label="blockers" data-testid="import-blockers">
    <h3>Blockers</h3>
    <ul>
      {#each files as { source, reason }, i (i)}
        <li data-testid="import-blocker-file">
          File <code>{source}</code> did not parse: {reason}. Its rows are missing below; fix the
          file or the profile.
        </li>
      {/each}
      {#each accounts as { name, postings }, i (i)}
        {const command = $derived(accountCreateCommand(name))}
        <li>
          Account <code>{name}</code>: {legsSkipped(postings)}. Create it:
          <code class="command">{command}</code
          ><button
            type="button"
            class="copy"
            aria-label="copy command"
            onclick={() => copy(command)}
          >
            copy
          </button>
        </li>
      {/each}
      {#each commodities as { name, postings }, i (i)}
        <li>
          Commodity <code>{name}</code>: {legsSkipped(postings)}.
          <a href={CURRENCIES_HREF}>Register it in Settings → Currencies</a>
        </li>
      {/each}
      {#each others as { cause, postings }, i (i)}
        <li>{cause}: {legsSkipped(postings)}</li>
      {/each}
    </ul>
    <button type="button" class="repreview" disabled={busy} onclick={onrepreview}>
      Re-preview
    </button>
  </section>
{/if}

<style lang="scss">
@use 'import';
@use 'mixins/focus';

section { @include import.block; }
h3 { @include import.block-title; }
ul { @include import.list; }
code { font-family: var(--bc-font-mono); }
a { color: var(--bc-accent); }

.command {
  background: var(--bc-surface-alt);
  padding: 0 var(--bc-space-1);
  user-select: all;
}

.copy {
  @include import.link-button;

  &:focus-visible { @include focus.focus-ring; }
}

.repreview { @include import.button; }
</style>
