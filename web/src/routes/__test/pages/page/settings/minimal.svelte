<script lang="ts">
import General from '#lib/settings/General.svelte';
import { SETTINGS } from '#lib/testing/settings.ts';

const INFO = {
  ...SETTINGS,
  financial_year_start_month: 1,
  display_commodity: 'USD',
  config_file_path: '/home/alice/.config/borrow-checker/config.toml',
};
</script>

<General info={INFO} />
