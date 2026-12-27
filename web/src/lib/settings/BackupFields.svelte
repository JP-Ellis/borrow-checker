<script lang="ts">
import { parseLimit, type SettingsText } from './backup.ts';

interface Props {
  text: SettingsText;
  disabled: boolean;
  onedit: (fields: Partial<SettingsText>) => void;
}

/** Where backups go, and which automatic ones are kept. */
const { text, disabled, onedit }: Props = $props();
</script>

<fieldset {disabled}>
  <label>
    <span class="label">Backup directory</span>
    <input
      class="box"
      data-testid="backup-dir"
      placeholder="(default)"
      value={text.dir}
      oninput={(event) => onedit({ dir: event.currentTarget.value })}
    >
  </label>
  {@render limit('Keep newest (count)', 'backup-retain-count', 'retainCount')}
  <p class="hint" data-testid="backup-retain-hint">
    Per automatic kind. Manual backups are kept until you delete them.
  </p>
  {@render limit('Keep for (days)', 'backup-retain-days', 'retainDays')}
  <label>
    <span class="label">Auto pre-migration backup</span>
    <input
      type="checkbox"
      data-testid="backup-auto"
      checked={text.autoPreMigration}
      onchange={(event) => onedit({ autoPreMigration: event.currentTarget.checked })}
    >
  </label>
</fieldset>

{#snippet limit(label: string, testid: string, field: 'retainCount' | 'retainDays')}
  {const invalid = $derived(parseLimit(text[field]) === undefined)}
  <label>
    <span class="label">{label}</span>
    <input
      class="box"
      inputmode="numeric"
      data-testid={testid}
      aria-invalid={invalid}
      aria-describedby={invalid ? `${testid}-error` : undefined}
      value={text[field]}
      oninput={(event) => onedit({ [field]: event.currentTarget.value })}
    >
  </label>
  {#if invalid}
    <p class="invalid" id={`${testid}-error`} role="alert">
      Not a whole number. Leave it blank for no limit.
    </p>
  {/if}
{/snippet}

<style lang="scss">
@use 'mixins/focus';

fieldset {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-3);
  min-width: 0;
  margin: 0;
  padding: 0;
  border: none;
}

label {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-1) var(--bc-space-3);
}

.label {
  width: 14rem;
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
}

.box {
  flex: 1;
  min-width: 0;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
  color: var(--bc-ink);
  background: var(--bc-surface-alt);
  border: 1px solid transparent;
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1) var(--bc-space-2);
  outline: none;

  &:focus { border-color: var(--bc-accent); }
  &:focus-visible { @include focus.focus-ring(2px); }
  &[aria-invalid='true'] { border-color: var(--bc-bad); }
}

.hint,
.invalid {
  margin: 0;
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
}

.invalid { color: var(--bc-bad); }
</style>
