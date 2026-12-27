<script lang="ts">
import Settings from '#lib/settings/Settings.svelte';
import { page } from '$app/state';

const query = $derived(page.url.searchParams);
</script>

<Settings wanted={query.get('section')} backup={query.get('backup')} />
