/** The requests of the report pages. Call each while a component initialises. */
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

/** What a report says of itself, or why it could not. */
export type Description = ReportInfo | ApiError;

/** A document that may answer an earlier run. */
export interface ReportRun extends Loaded<ReportDocument> {
  /** Whether `value` answers the present parameters. */
  readonly answers: boolean;
}

/** Loads the saved reports, by name. */
export function reportDefinitions(): Loaded<ReportDefinitionInfo[]> {
  return current(
    () => ({}),
    () => call('list_report_definitions'),
  );
}

/** Loads the description of each report in `names`. One that fails does not hide the others. */
export function reportDescriptions(
  names: () => readonly string[] | undefined,
): Loaded<ReadonlyMap<string, Description>> {
  return current(names, async (all) => {
    const described = all.map(
      async (name): Promise<[string, Description]> => [
        name,
        await call('describe_report', { name }).then(({ value }) => value, asApiError),
      ],
    );
    return { value: new Map(await Promise.all(described)), warnings: [] };
  });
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
 * it.
 */
export function reportRun(args: () => RunReportArgs | undefined): ReportRun {
  const { loaded, answers } = latest(args, (wanted) => call('run_report', wanted));
  return {
    get value() {
      return loaded.valueKey?.args.name === args()?.name ? loaded.value : undefined;
    },
    get answers() {
      return answers();
    },
    get error() {
      return loaded.error;
    },
    get busy() {
      return loaded.busy;
    },
  };
}
