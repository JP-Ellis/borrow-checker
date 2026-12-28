import {
  type ApiError,
  call,
  type RegisterPage,
  type RegisterRequest,
  type RegisterRow,
} from '#lib/api/generated/contract.ts';
import { asApiError, resource } from '#lib/resource.svelte.ts';

/** Rows per request. */
export const PAGE_SIZE = 100;

/** Which rows a register holds. */
export type RegisterScope = Omit<RegisterRequest, 'cursor' | 'limit'>;

/**
 * What asks for the next page. The scroll handler asks on every event, so it
 * never repeats a request that failed. A press of the button does.
 */
export type ExtendTrigger = 'scroll' | 'button';

const NONE: readonly RegisterRow[] = [];

export interface RegisterPages {
  /**
   * Newest first, each transaction once. They stay while another scope loads,
   * and after it fails.
   */
  readonly rows: readonly RegisterRow[];
  /** The accounts whose postings make up the amounts of `rows`. */
  readonly accounts: readonly string[];
  /** Whether archived sub-accounts shape any matching row, loaded or not. */
  readonly includesArchived: boolean;
  /** Whether `rows` answer the scope the page now shows. */
  readonly current: boolean;
  /** Matching rows, loaded or not. */
  readonly total: number;
  /** Whether rows remain to load. */
  readonly more: boolean;
  /** Whether a request is outstanding. */
  readonly busy: boolean;
  /** Why the latest request failed, until one succeeds or the scope changes. */
  readonly error: ApiError | undefined;
  /** Loads the next page, or repeats the request that failed. */
  extend(trigger: ExtendTrigger): void;
  /** Loads as many rows as are shown, from the first. */
  refetch(): void;
}

/**
 * The register of `scope()`, a page at a time. A change of `scope` or `epoch`
 * replaces the rows once the reply arrives. Call it while a component
 * initialises.
 */
export function registerPages(
  scope: () => RegisterScope,
  epoch: () => number,
  load: (request: RegisterRequest) => Promise<RegisterPage> = fetchPage,
): RegisterPages {
  const first = resource(
    () => ({ scope: scope(), epoch: epoch() }),
    // A reload that asked for one page would drop the rows below it.
    ({ scope }): Promise<RegisterPage> =>
      load({ ...scope, cursor: null, limit: Math.max(PAGE_SIZE, loaded?.rows.length ?? 0) }),
  );
  // Changes only with the page itself. Read directly, `first.value` would also
  // reset `loaded` when a reload starts.
  const reply = $derived(first.value);
  /** `extend` appends to it. The next reply to `first` starts it afresh. */
  let loaded: RegisterPage | undefined = $derived(reply);
  /** The latest `extend`. It means nothing once `loaded` is another object. */
  let extension = $state.raw<{ of: RegisterPage; error?: ApiError }>();

  const current = $derived(
    first.valueKey !== undefined &&
      JSON.stringify(first.valueKey.scope) === JSON.stringify(scope()),
  );
  const latest = $derived(extension?.of === loaded ? extension : undefined);
  const busy = $derived(first.busy || (latest !== undefined && latest.error === undefined));
  const error = $derived(first.error ?? latest?.error);

  async function extend(trigger: ExtendTrigger): Promise<void> {
    if (busy || (error !== undefined && trigger === 'scroll')) return;
    if (first.error !== undefined) {
      first.refetch();
      return;
    }
    const of = loaded;
    if (of === undefined || of.next_cursor === null) return;
    extension = { of };
    try {
      const page = await load({ ...scope(), cursor: of.next_cursor, limit: PAGE_SIZE });
      if (extension?.of !== of) return;
      extension = undefined;
      // Dropped while a reload runs, whose limit did not count these rows.
      if (loaded === of && !first.busy) loaded = append(of, page);
    } catch (cause) {
      if (extension?.of === of) extension = { of, error: asApiError(cause) };
    }
  }

  return {
    get rows() {
      return loaded?.rows ?? NONE;
    },
    get accounts() {
      return loaded?.account_ids ?? [];
    },
    get includesArchived() {
      return loaded?.includes_archived ?? false;
    },
    get current() {
      return current;
    },
    get total() {
      return loaded?.total ?? 0;
    },
    get more() {
      return loaded?.next_cursor != null;
    },
    get busy() {
      return busy;
    },
    get error() {
      return error;
    },
    extend: (trigger) => void extend(trigger),
    refetch: () => first.refetch(),
  };
}

async function fetchPage(request: RegisterRequest): Promise<RegisterPage> {
  return (await call('register_page', { request })).value;
}

/** A transaction whose date moved between two requests can be in both pages. */
function append(before: RegisterPage, page: RegisterPage): RegisterPage {
  const ids = new Set(page.rows.map((row) => row.transaction.id));
  return {
    ...page,
    rows: [...before.rows.filter((row) => !ids.has(row.transaction.id)), ...page.rows],
  };
}
