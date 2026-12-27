<script lang="ts">
import type { DecimalString } from '#lib/api/generated/contract.ts';
import Num from '#lib/components/Num.svelte';
import StatusPill from '#lib/components/StatusPill.svelte';
import TagToken from '#lib/components/TagToken.svelte';

const NOTHING = { value: '0.00' as DecimalString, currency_code: 'USD' };
</script>

<div class="page page-dashboard">
  <p>dashboard — coming in phase 2</p>
  <Num money={NOTHING} /><TagToken label="example:tag" /><StatusPill label="ok" tone="good" />
</div>
