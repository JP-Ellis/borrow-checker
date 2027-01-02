<script lang="ts">
import type { PluginInfo } from '#lib/api/generated/contract.ts';
import Plugins from '#lib/plugins/Plugins.svelte';

const PLUGINS: PluginInfo[] = [
  {
    name: 'commbank-au',
    kind: 'importer',
    sdk_abi: 1,
    file_name: 'commbank-au.wasm',
    source_path: '/plugins/commbank-au.wasm',
    is_deprecated: false,
  },
  {
    name: 'amex-au',
    kind: 'importer',
    sdk_abi: 1,
    file_name: 'amex-au.wasm',
    source_path: '/plugins/amex-au.wasm',
    is_deprecated: true,
  },
  {
    name: 'card-split',
    kind: 'reporter',
    sdk_abi: 1,
    file_name: 'card-split.wasm',
    source_path: '/plugins/card-split.wasm',
    is_deprecated: false,
  },
];
</script>

<Plugins plugins={{ value: PLUGINS, error: undefined }} />
