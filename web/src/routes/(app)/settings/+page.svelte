<script lang="ts">
import { ACCOUNTS_HREF, entryFromQuery } from '#lib/account-links.ts';
import Settings from '#lib/settings/Settings.svelte';
import { goto } from '$app/navigation';
import { page } from '$app/state';

const query = $derived(page.url.searchParams);
</script>

<Settings
  wanted={query.get('section')}
  backup={query.get('backup')}
  entry={entryFromQuery(query)}
  onentered={() => void goto(ACCOUNTS_HREF, { replace: true, reset: false })}
/>
