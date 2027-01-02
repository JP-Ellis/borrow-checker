<script lang="ts">
import ReportList from '#lib/reports/ReportList.svelte';
</script>

<ReportList
  definitions={{ value: [], error: undefined }}
  descriptions={new Map()}
  href={(name) => `#${name}`}
/>
