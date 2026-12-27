<script lang="ts">
import type { SettingsInfo } from '#lib/api/generated/contract.ts';
import { fileName, financialYearStart } from './general.ts';

/** The configuration, which only an edit of the config file changes. */
const { info }: { info: SettingsInfo } = $props();
</script>

<div class="page general">
  <div class="panel">
    <section>
      <h2>Financial Year</h2>
      <dl>
        <div class="field">
          <dt>Start</dt>
          <dd>
            {financialYearStart(info.financial_year_start_month, info.financial_year_start_day)}
          </dd>
        </div>
        <div class="field">
          <dt>Fortnightly anchor</dt>
          <dd>{info.fortnightly_anchor ?? 'not set'}</dd>
        </div>
      </dl>
    </section>

    <section>
      <h2>Display</h2>
      <dl>
        <div class="field">
          <dt>Currency</dt>
          <dd>{info.display_commodity}</dd>
        </div>
      </dl>
    </section>

    <section>
      <h2>Data</h2>
      <dl>
        <div class="field">
          <dt>Database</dt>
          <dd>{fileName(info.db_path)}</dd>
        </div>
        <div class="field">
          <dt>Plugin directories</dt>
          <dd>
            {#if info.plugin_paths.length === 0}
              <span class="muted">none configured</span>
            {:else}
              <ul>
                {#each info.plugin_paths as path, i (i)}
                  <li>{path}</li>
                {/each}
              </ul>
            {/if}
          </dd>
        </div>
      </dl>
    </section>

    <p class="hint">
      To change settings, edit
      <code>{info.config_file_path ?? 'the borrow-checker config file'}</code>
    </p>
  </div>
</div>

<style lang="scss">
.general {
  padding: var(--bc-space-5);
  max-width: 900px;
}

.panel {
  max-width: 640px;
  padding: var(--bc-space-7);
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-6);
}

section {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-4);
}

h2 {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  font-weight: 600;
  color: var(--bc-ink-soft);
  text-transform: uppercase;
  letter-spacing: 0.06em;
  margin: 0;
  padding-bottom: var(--bc-space-2);
  border-bottom: 1px solid var(--bc-border);
}

dl {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-3);
  margin: 0;
}

.field {
  display: grid;
  grid-template-columns: 14ch 1fr;
  gap: var(--bc-space-4);
  align-items: baseline;
}

dt {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
}

dd {
  min-width: 0;
  overflow-wrap: anywhere;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-ink);
  margin: 0;
}

ul {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
}

.muted {
  color: var(--bc-ink-dim);
  font-style: italic;
}

.hint {
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
  margin: 0;
  padding-top: var(--bc-space-4);
  border-top: 1px solid var(--bc-border);
}

code {
  overflow-wrap: anywhere;
  font-family: var(--bc-font-mono);
  color: var(--bc-string);
  background: var(--bc-surface-accent);
  padding: 0 var(--bc-space-1);
  border-radius: var(--bc-radius-kbd);
}
</style>
