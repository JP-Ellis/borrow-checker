<script lang="ts">
import type { ReportParam } from '#lib/api/generated/contract.ts';
import { paramsFromQuery, reportHref, unreadParams } from '#lib/reports/params.ts';
import ReportView from '#lib/reports/ReportView.svelte';
import { reportInfo, reportRun } from '#lib/reports/requests.svelte.ts';
import { allAccounts, allTags } from '#lib/requests.svelte.ts';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import { searchOf } from '#lib/url-state.ts';
import { goto } from '$app/navigation';
import { page } from '$app/state';
import type { PageProps } from './$types';

const { params }: PageProps = $props();

const filter = useFilter();
const info = reportInfo(() => params.name);
const specs = $derived(info.value?.params ?? []);

/** The address's parameters. A change is here before its navigation ends, so that the next one keeps it. */
let query = $derived(new URLSearchParams(page.url.search));
const values = $derived(paramsFromQuery(specs, query));

const report = reportRun(() => info.value && { name: params.name, params: values });
const accounts = allAccounts();
const tags = allTags();

function setParams(changed: ReportParam[]) {
  const href = reportHref(params.name, changed, query);
  query = new URLSearchParams(searchOf(href));
  void goto(href, { reset: false });
}

$effect(() => {
  const title = (report.answers ? report.value?.title : undefined) ?? info.value?.title;
  document.title = title === undefined ? 'borrow-checker' : `${title} · borrow-checker`;
  return () => {
    document.title = 'borrow-checker';
  };
});
</script>

{#key params.name}
  <ReportView
    name={params.name}
    {info}
    {report}
    {values}
    ignored={info.value === undefined ? [] : unreadParams(specs, query)}
    nodes={accounts.value ?? []}
    tags={tags.value ?? []}
    listHref={filter.href('/reports')}
    resetHref={reportHref(params.name, [], query)}
    onparams={setParams}
  />
{/key}
