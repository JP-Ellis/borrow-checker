/** The requests of the report pages. Call each while a component initialises. */
import { untrack } from 'svelte';
import { on } from 'svelte/events';
import { SvelteMap } from 'svelte/reactivity';
import {
  type ApiError,
  call,
  type ReportDefinitionInfo,
  type ReportDocument,
  type ReportInfo,
  type RunReportArgs,
} from '#lib/api/generated/contract.ts';
import { current, type Loaded, latest } from '#lib/requests.svelte.ts';
import { asApiError } from '#lib/resource.svelte.ts';
import { useWriteEpoch } from '#lib/write-epoch.svelte.ts';

/** What a report says of itself, or why it could not. */
export type Description = ReportInfo | ApiError;

/** A document that may answer an earlier run. */
export interface ReportRun extends Loaded<ReportDocument> {
  /** Whether `value` answers the present parameters. */
  readonly answers: boolean;
  /**
   * Whether `value` must not show. It is so from a failed run for other
   * parameters than the ones it answers until a run answers.
   */
  readonly withheld: boolean;
}

/** Loads the saved reports, by name. */
export function reportDefinitions(): Loaded<ReportDefinitionInfo[]> {
  return current(
    () => ({}),
    () => call('list_report_definitions'),
  );
}

/**
 * Loads the description of each report in `names`, and again after a write and
 * when the window regains focus. Each is there as soon as its own reply is.
 */
export function reportDescriptions(
  names: () => readonly string[] | undefined,
): ReadonlyMap<string, Description> {
  const writes = useWriteEpoch();
  const found = new SvelteMap<string, Description>();
  let reloads = $state(0);
  $effect(() =>
    on(window, 'focus', () => {
      reloads += 1;
    }),
  );
  // A reload of the list gives a new array with the same names.
  const wanted = $derived(JSON.stringify(names() ?? []));
  const request = $derived({ wanted, writes: writes.value, reloads });

  $effect(() => {
    const all = JSON.parse(request.wanted) as string[];
    let live = true;
    untrack(() => {
      for (const name of [...found.keys()]) if (!all.includes(name)) found.delete(name);
    });
    for (const name of all) {
      void call('describe_report', { name })
        .then(({ value }) => value, asApiError)
        .then((description) => {
          if (live) found.set(name, description);
        });
    }
    return () => {
      live = false;
    };
  });
  return found;
}

/**
 * Loads the parameters that the report takes. A write can add a choice or move
 * a default, so it loads them again and keeps the last ones until they arrive.
 */
export function reportInfo(name: () => string): Loaded<ReportInfo> {
  return current(
    () => ({ name: name() }),
    (args) => call('describe_report', args),
  );
}

/**
 * Runs the report. The last document stays in `value` while the report runs
 * again, also with other parameters, and after a failure. Another report drops
 * it. An error stays while the same parameters are tried again.
 */
export function reportRun(args: () => RunReportArgs | undefined): ReportRun {
  const { loaded, answers } = latest(args, (wanted) => call('run_report', wanted));
  const wanted = $derived(JSON.stringify(args()));
  /** How the last run to end failed. */
  let failed = $state.raw<{ args: string; error: ApiError; refused: boolean }>();
  $effect(() => {
    if (loaded.busy) return;
    failed = loaded.error && { args: wanted, error: loaded.error, refused: !answers() };
  });
  return {
    get value() {
      return loaded.valueKey?.args.name === args()?.name ? loaded.value : undefined;
    },
    get answers() {
      return answers();
    },
    get withheld() {
      return loaded.busy ? failed?.refused === true : loaded.error !== undefined && !answers();
    },
    get error() {
      return loaded.error ?? (loaded.busy && failed?.args === wanted ? failed.error : undefined);
    },
    get busy() {
      return loaded.busy;
    },
  };
}
