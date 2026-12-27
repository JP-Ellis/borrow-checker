<script lang="ts">
import { ApiError } from '#lib/api/generated/contract.ts';
import Plugins from '#lib/plugins/Plugins.svelte';

const failure = new ApiError({
  kind: 'internal',
  detail: 'plugin registry failed to initialise',
});
</script>

<Plugins plugins={{ value: undefined, error: failure }} />
