<script lang="ts">
import { tick, untrack } from 'svelte';
import { SvelteMap } from 'svelte/reactivity';
import type {
  AccountNode,
  ReportBlock,
  ReportInfo,
  ReportParam,
  TagInfo,
} from '#lib/api/generated/contract.ts';
import AttentionMark from '#lib/components/AttentionMark.svelte';
import { accountPaths } from '#lib/components/account-path.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import SkeletonBar from '#lib/components/SkeletonBar.svelte';
import type { Loaded } from '#lib/requests.svelte.ts';
import { seriesTokens } from './chart/colours.ts';
import ReportChart from './chart/ReportChart.svelte';
import { groupAnchor, keyed, startsOpen } from './groups.ts';
import ReportNote from './ReportNote.svelte';
import ReportParams from './ReportParams.svelte';
import ReportSection from './ReportSection.svelte';
import ReportStats from './ReportStats.svelte';
import ReportTable from './ReportTable.svelte';
import ReportTransactions from './ReportTransactions.svelte';
import type { ReportRun } from './requests.svelte.ts';

interface Props {
  /** The report's name in the address. */
  name: string;
  info: Loaded<ReportInfo>;
  report: ReportRun;
  /** The values that the address gives. */
  values: readonly ReportParam[];
  /** The keys in the address whose value the report does not use. */
  ignored: readonly string[];
  /** Every account. */
  accounts: Loaded<AccountNode[]>;
  /** Every tag. */
  tags: Loaded<TagInfo[]>;
  /** The address of the list of reports. */
  listHref: string;
  /** The address of this report without parameters. */
  resetHref: string;
  /** Receives every value given, after one of them changed. */
  onparams: (values: ReportParam[]) => void;
}

/**
 * One report: its parameters, then its document. The document stays, dimmed,
 * while the report runs again. Create a new view for another report, because
 * this one remembers what the reader folded.
 */
const {
  name,
  info,
  report,
  values,
  ignored,
  accounts,
  tags,
  listHref,
  resetHref,
  onparams,
}: Props = $props();

const SKELETON_WIDTHS = ['14rem', '100%', '100%', '60%'];

/** The document, unless the parameters in the form have failed to give one. */
const shown = $derived(report.withheld ? undefined : report.value);
/** Whether the document or the form is about to change. */
const busy = $derived(report.busy || info.busy);
const tokens = $derived(report.value && seriesTokens(report.value));
const sections = $derived(
  keyed(report.value?.sections ?? [], ({ title }) => title).map(({ key, item }) => ({
    key,
    section: item,
    blocks: keyed(item.blocks, (block) => Object.keys(block)[0]),
  })),
);
const nodes = $derived(accounts.value ?? []);

const failures = $derived.by(() => {
  const texts: string[] = [];
  if (report.error !== undefined) {
    const text = `Couldn't run the report: ${report.error.message}`;
    texts.push(shown === undefined ? text : `${text}. The report below is from before it.`);
  }
  if (info.error !== undefined) {
    texts.push(
      info.value === undefined
        ? `Couldn't load the report: ${info.error.message}`
        : `Couldn't reload the parameters: ${info.error.message}. The form shows the parameters from before it.`,
    );
  }
  for (const [what, { value, error }] of [
    ['accounts', accounts],
    ['tags', tags],
  ] as const) {
    if (value === undefined && error !== undefined) {
      texts.push(`Couldn't load the ${what}: ${error.message}`);
    }
  }
  return texts;
});
/** Whether the report itself has failed, so that there is no document to wait for. */
const failed = $derived(
  report.error !== undefined || (info.error !== undefined && info.value === undefined),
);

/** What a screen reader hears once a run has ended. */
let announced = $state('');
$effect(() => {
  if (!busy && shown !== undefined) announced = shown.title;
});

// MARK: Folding

/** Whether each section is unfolded, by its key. */
const unfolded = new SvelteMap<string, boolean>();
/** Whether each group of transactions is open, by its key. One never opened has no entry. */
const opened = new SvelteMap<string, boolean>();
const open = $derived(new Set([...opened].filter(([, is]) => is).map(([key]) => key)));

function groupsOf(block: ReportBlock) {
  return 'transactions' in block ? block.transactions.groups : [];
}

// A document decides only for the sections and groups that no earlier one had,
// so a new run never folds away what someone is reading.
$effect.pre(() => {
  for (const { key, section, blocks } of sections) {
    untrack(() => {
      if (!unfolded.has(key)) unfolded.set(key, !section.collapsed);
      for (const group of blocks.flatMap(({ item }) => startsOpen(groupsOf(item)))) {
        if (!opened.has(group)) opened.set(group, true);
      }
    });
  }
});

/** Opens the group `key` and its section, and takes the reader to it. */
async function reveal(key: string) {
  const home = sections.find(({ blocks }) =>
    blocks.some(({ item }) => groupsOf(item).some((group) => group.key === key)),
  );
  if (home !== undefined) unfolded.set(home.key, true);
  opened.set(key, true);
  await tick();
  const group = document.getElementById(groupAnchor(key));
  group?.scrollIntoView();
  group?.querySelector('button')?.focus({ preventScroll: true });
}
</script>

<div class="page report">
  <a class="back" href={listHref}>‹ reports</a>
  <!-- It stays in place, because a new live region says nothing. -->
  <p class="sr-only" role="status">{announced}</p>
  <header class={{ busy: shown && busy }} aria-busy={busy}>
    <h1>{shown?.title ?? info.value?.title ?? name}</h1>
    {#if shown && shown.subtitle !== null}
      <p>{shown.subtitle}</p>
    {/if}
  </header>

  {#if info.value}
    <ReportParams
      specs={info.value.params}
      {values}
      accounts={accountPaths(nodes)}
      tags={tags.value ?? []}
      onchange={onparams}
    />
  {/if}

  {#if ignored.length > 0}
    <ul class="warnings" aria-label="ignored parameters">
      {#each ignored as key (key)}
        <li>
          <AttentionMark />
          The address gives “{key}” a value that the report did not use.
        </li>
      {/each}
    </ul>
  {/if}

  {#each failures as message (message)}
    <ErrorBanner {message} />
  {/each}
  {#if failed && (values.length > 0 || ignored.length > 0)}
    <a class="reset" href={resetHref}>Reset parameters</a>
  {/if}

  {#if report.value && tokens}
    <!-- Hidden, it keeps the draft of an open editor. -->
    <div class={['body', { busy }]} aria-busy={busy} hidden={report.withheld}>
      {#if report.value.warnings.length > 0}
        <ul class="warnings" aria-label="report warnings">
          {#each report.value.warnings as warning, i (i)}
            <li><AttentionMark /> {warning}</li>
          {/each}
        </ul>
      {/if}
      {#each sections as { key, section, blocks } (key)}
        <ReportSection
          {section}
          bind:open={() => unfolded.get(key) ?? !section.collapsed, (is) => unfolded.set(key, is)}
        >
          {#each blocks as { key, item: block } (key)}
            {#if 'stats' in block}
              <ReportStats stats={block.stats} />
            {:else if 'table' in block}
              <ReportTable table={block.table} ontarget={reveal} />
            {:else if 'chart' in block}
              <ReportChart chart={block.chart} {tokens} />
            {:else if 'note' in block}
              <ReportNote note={block.note} />
            {:else}
              <ReportTransactions
                block={block.transactions}
                {nodes}
                {open}
                ontoggle={(group) => opened.set(group, !open.has(group))}
              />
            {/if}
          {/each}
        </ReportSection>
      {/each}
    </div>
  {/if}
  {#if !shown && !failed}
    <div class="body">
      {#each SKELETON_WIDTHS as width, i (i)}
        <SkeletonBar {width} />
      {/each}
    </div>
  {/if}
</div>

<style lang="scss">
@use 'mixins/focus';

.report,
.body {
  display: flex;
  flex-direction: column;
}

.report {
  gap: var(--bc-space-5);
  max-width: 1100px;
}

.body { gap: var(--bc-space-7); }
.body[hidden] { display: none; }

/* The delay keeps a quick reply from flickering. */
.busy {
  opacity: 0.4;
  transition: opacity var(--bc-duration-fast) var(--bc-ease-out) 150ms;
}

h1 {
  font-size: var(--bc-text-page-title);
  color: var(--bc-ink);
  overflow-wrap: anywhere;
}

header p {
  color: var(--bc-ink-soft);
  overflow-wrap: anywhere;
}

a {
  align-self: start;
  color: var(--bc-accent);

  &:focus-visible { @include focus.focus-ring(2px); }
}

.back {
  font-size: var(--bc-text-caption);
  text-decoration: none;
}

.warnings {
  list-style: none;
  padding: 0;
  color: var(--bc-warn);
  overflow-wrap: anywhere;
}
</style>
