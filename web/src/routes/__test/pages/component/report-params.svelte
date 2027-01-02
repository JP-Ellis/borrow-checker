<script lang="ts">
import type {
  ReportParam,
  ReportParamKind,
  ReportParamSpec,
  ReportParamValue,
} from '#lib/api/generated/contract.ts';
import { paramsFromQuery, reportHref } from '#lib/reports/params.ts';
import ReportParams from '#lib/reports/ReportParams.svelte';
import Specimen from '../../Specimen.svelte';

const ACCOUNTS = [
  { id: 'a1', name: 'Assets :: Bank' },
  { id: 'a2', name: 'Liabilities :: Card' },
];
const TAGS = [
  { id: 't1', path: 'person:alex' },
  { id: 't2', path: 'person:sam' },
];

const ROWS: readonly [label: string, kind: ReportParamKind, value: ReportParamValue][] = [
  [
    'Statement',
    {
      choice: [
        { value: '2026-12', label: '16 Nov to 15 Dec' },
        { value: '2026-11', label: '16 Oct to 15 Nov' },
      ],
    },
    { choice: '2026-12' },
  ],
  ['Heading', 'text', { text: 'Card split' }],
  ['Paid on', 'date', { date: '2026-12-29' }],
  ['Window', 'range', { range: { from: '2026-11-16', until: '2026-12-16' } }],
  ['Card', 'account', { account: 'Liabilities:Card' }],
  ['Owner', 'tag', { tag: 'person:alex' }],
  ['Show paid', 'boolean', { boolean: true }],
];

const VALUES: readonly ReportParam[] = ROWS.map(([key, , value]) => ({ key, value }));
function specs(patch: Partial<ReportParamSpec>, defaults = false): ReportParamSpec[] {
  return ROWS.map(([label, kind, value]) => ({
    key: label,
    label,
    kind,
    required: false,
    default: defaults ? value : null,
    ...patch,
  }));
}

const OPTIONAL = specs({});
const DEFAULTED = specs({}, true);
const REQUIRED = specs({ required: true });
const ODD: ReportParamSpec[] = [
  ...specs({}).filter(
    ({ kind }) => typeof kind === 'object' || kind === 'account' || kind === 'tag',
  ),
  {
    key: 'long',
    label: 'Wohnungsbaugenossenschaftsmitgliedsbeitragsabrechnung <b>plain</b>',
    kind: 'range',
    required: false,
    default: null,
  },
  { key: 'empty', label: 'Empty', kind: 'range', required: false, default: null },
];
const ODD_VALUES: readonly ReportParam[] = [
  { key: 'Statement', value: { choice: '1999-01' } },
  { key: 'Card', value: { account: 'Liabilities:Gone' } },
  { key: 'Owner', value: { tag: 'old:tag' } },
  { key: 'long', value: { range: { from: '2026-12-16', until: '2026-11-16' } } },
  { key: 'empty', value: { range: { from: '2026-12-16', until: '2026-12-16' } } },
];

let address = $state('/reports/split');
const given = $derived(
  paramsFromQuery(DEFAULTED, new URL(address, 'http://localhost').searchParams),
);
const keep = () => {};
</script>

{#snippet form(
  shown: readonly ReportParamSpec[],
  values: readonly ReportParam[],
  onchange: (values: ReportParam[]) => void,
)}
  <ReportParams specs={shown} {values} accounts={ACCOUNTS} tags={TAGS} {onchange} />
{/snippet}

<div class="showcase">
  <Specimen caption="live, each with a default">
    {@render form(DEFAULTED, given, (values) => {
      address = reportHref('split', values, new URLSearchParams());
    })}
    <p class="address">{address}</p>
  </Specimen>
  <Specimen caption="optional, given">{@render form(OPTIONAL, VALUES, keep)}</Specimen>
  <Specimen caption="required, given, each with a default">
    {@render form(specs({ required: true }, true), VALUES, keep)}
  </Specimen>
  <Specimen caption="optional, not given">{@render form(OPTIONAL, [], keep)}</Specimen>
  <Specimen caption="required, not given">{@render form(REQUIRED, [], keep)}</Specimen>
  <Specimen caption="values that are not on offer, and bad ranges">
    {@render form(ODD, ODD_VALUES, keep)}
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}

.address {
  margin-top: 8px;
  overflow-wrap: anywhere;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
}
</style>
