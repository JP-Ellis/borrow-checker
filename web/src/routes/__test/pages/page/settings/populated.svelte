<script lang="ts">
import Settings from '#lib/settings/Settings.svelte';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';

// The other sections open from here, on the server's own data.
provideCatalog({ snapshot: null, failed: false, refresh: () => {} });
provideCurrencies({ list: [], refresh: () => {} });
provideToasts(new ToastStore());
provideWriteEpoch(new WriteEpoch());
provideSettings(
  settingsStore({
    ...SETTINGS,
    fortnightly_anchor: '2026-01-15',
    db_path: '/Users/alice/Library/Application Support/borrow-checker/db.sqlite',
    plugin_paths: [
      '/Users/alice/Library/Application Support/borrow-checker/plugins',
      '/usr/local/share/borrow-checker/plugins',
    ],
    config_file_path: '/Users/alice/Library/Application Support/borrow-checker/config.toml',
  }),
);
</script>

<Settings wanted={null} backup={null} entry={null} onentered={() => {}} />
