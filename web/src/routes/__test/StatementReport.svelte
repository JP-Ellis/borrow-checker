<script lang="ts">
import type { ComponentProps } from 'svelte';
import type { ReportParam } from '#lib/api/generated/contract.ts';
import ReportView from '#lib/reports/ReportView.svelte';
import { accountsOf, provideEditing } from '#lib/testing/editing.ts';
import { statementDocument, statementInfo, transactionBlocks } from '#lib/testing/reports.ts';

/** The page of a card statement, in the state that `patch` gives it. */
const { patch = {} }: { patch?: Partial<ComponentProps<typeof ReportView>> } = $props();

provideEditing();

const DOCUMENT = statementDocument();
const NODES = accountsOf(
  transactionBlocks().flatMap(({ groups }) =>
    groups.flatMap(({ items }) => items.map(({ transaction }) => transaction)),
  ),
);
let values = $state.raw<ReportParam[]>([]);
</script>

<ReportView
  name="split"
  info={{ value: statementInfo(), error: undefined, busy: false }}
  report={{ value: DOCUMENT, answers: true, withheld: false, error: undefined, busy: false }}
  {values}
  ignored={[]}
  accounts={{ value: NODES, error: undefined, busy: false }}
  tags={{ value: [], error: undefined, busy: false }}
  listHref="#list"
  resetHref="#reset"
  onparams={(changed) => (values = changed)}
  {...patch}
/>
