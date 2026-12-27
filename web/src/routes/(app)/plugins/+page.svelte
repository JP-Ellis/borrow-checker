<script lang="ts">
import { call } from '#lib/api/generated/contract.ts';
import Plugins from '#lib/plugins/Plugins.svelte';
import { resource } from '#lib/resource.svelte.ts';

const plugins = resource(
  () => 'list_plugins' as const,
  async (command) => (await call(command)).value,
);
</script>

<Plugins {plugins} />
