<script lang="ts">
import { reportHref } from '#lib/reports/params.ts';
import ReportList from '#lib/reports/ReportList.svelte';
import { reportDefinitions, reportDescriptions } from '#lib/reports/requests.svelte.ts';
import { page } from '$app/state';

const definitions = reportDefinitions();
const descriptions = reportDescriptions(() =>
  definitions.value?.filter(({ installed }) => installed).map(({ name }) => name),
);
</script>

<ReportList
  {definitions}
  descriptions={descriptions.value ?? new Map()}
  href={(name) => reportHref(name, [], new URLSearchParams(page.url.search))}
/>
