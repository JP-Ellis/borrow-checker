// Generated from `crates/bc-api` by `mise run gen:api`. Do not edit.

// MARK: Types

/**
 * One account with every field the account-management page edits.
 *
 * Unlike [`AccountNode`] it carries archived accounts, and it carries
 * `event_count`, the base a later `update_account` call hands back.
 */
export type AccountDetail = {
  /** Stable account ID. */
  id: string,
  /** Display name, the last path segment. */
  name: string,
  /**
   * Display path from the root, joined by `" :: "`, e.g.
   * `Assets :: Bank :: Checking`; the form `AccountRef.name` uses.
   */
  path: string,
  /** Parent account ID, or `None` for a root. */
  parent_id: string | null,
  /** Account type. */
  account_type: AccountType,
  /** Free-text description. */
  description: string | null,
  /**
   * Allowed commodity codes, in order; the first is the display default
   * and an empty list means unrestricted.
   */
  commodity_codes: Array<string>,
  /** Tags attached to this account. */
  tags: Array<TagInfo>,
  /** Date the account opened, or `None` if undeclared. */
  opened_on: IsoDate | null,
  /** Date the account closed, or `None` while open. */
  closed_on: IsoDate | null,
  /** Whether the account is archived. */
  archived: boolean,
  /** Acquisition record; `Some` when any acquisition field is set. */
  acquisition: AcquisitionDto | null,
  /** Events recorded against the account, the optimistic-concurrency base. */
  event_count: number,
};

/** A single node in the account tree sidebar. */
export type AccountNode = {
  /** Stable identifier used in routing (`/accounts/:id`). */
  id: string,
  /** Display name. */
  name: string,
  /** Last-four mask, e.g. `"4421"`. `None` for non-bank accounts. */
  mask: string | null,
  /** Current balance in the account's default commodity, or `None` if no commodity is configured. */
  balance: Amount | null,
  /**
   * Per-commodity totals over this account and every descendant, archived
   * ones and own postings included. The first entry is the account's own default
   * commodity when it has one, then first-seen order. Empty when the
   * subtree holds no postings.
   */
  rollup: Array<Amount>,
  /**
   * The commodities whose `rollup` total includes money an archived
   * descendant holds.
   */
  rollup_archived: Array<string>,
  /**
   * Whether any account sits below this one. An archived one counts, and is
   * not itself listed.
   */
  has_sub_accounts: boolean,
  /**
   * Whether the account holds postings of its own, whatever they sum to.
   * Separates a zero `balance` from an account with nothing posted.
   */
  has_postings: boolean,
  /** `Some(parent_id)` for child accounts, `None` for top-level groups. */
  parent_id: string | null,
  /** Account type (asset, liability, equity, income, or expense). */
  account_type: AccountType,
  /** Tags attached to this account. */
  tags: Array<TagInfo>,
  /** Date the account was opened, or `None` if not recorded. */
  opened_on: IsoDate | null,
  /** Date the account was closed, or `None` if still open. */
  closed_on: IsoDate | null,
};

/**
 * A set of changes to one account; an absent field is left unchanged.
 *
 * A field that can be cleared, a double option in Rust, is `null` on the wire
 * to clear it.
 */
export type AccountPatchDto = {
  /** New display name. */
  name?: string,
  /** New parent ID; `null` makes the account a root. */
  parent_id?: string | null,
  /** New description; `null` clears it. */
  description?: string | null,
  /** Replacement tag ID set. */
  tag_ids?: Array<string>,
  /**
   * Replacement commodity codes, in order; the first is the display
   * default and an empty list means unrestricted.
   */
  commodity_codes?: Array<string>,
  /** New opening date; `null` clears it. */
  opened_on?: IsoDate | null,
  /** Corrected closing date; valid only on an account already closed. */
  closed_on?: IsoDate,
  /**
   * Replacement acquisition record, for an account that tracks a physical
   * asset.
   */
  acquisition?: AcquisitionDto,
};

/** A reference to an account carrying both its stable identifier and display name. */
export type AccountRef = {
  /** Stable account identifier — matches [`AccountNode::id`]. */
  id: string,
  /** Human-readable display name, e.g. `"Assets :: Smart Access"`. */
  name: string,
};

/** Windowed account statistics for the dashboard. */
export type AccountStats = {
  /**
   * In-window net inflow. Per transaction, the scope's legs net; a positive
   * net counts here.
   */
  inflow: Amount,
  /**
   * In-window net outflow, as a non-negative magnitude. Per transaction, a
   * negative net of the scope's legs counts here.
   */
  outflow: Amount,
  /**
   * In-window movement between legs of the scope (for a rolled-up parent,
   * transfers between its descendants); non-negative.
   */
  internal: Amount,
  /** `inflow − outflow` (signed). */
  net: Amount,
  /** Running balance at the window start. */
  opening_balance: Amount,
  /** Running balance at the window end (period-end closing balance). */
  closing_balance: Amount,
  /**
   * Count of distinct in-window transactions involving the account
   * (commodity-agnostic; matches the register's row count).
   */
  tx_count: number,
  /**
   * Real (unfiltered) running balance at the window end; `Some` only when a
   * filter was active, for a muted reference alongside the filtered figure.
   */
  real_closing: Amount | null,
  /**
   * Earliest posting date over the scope, unwindowed; `None` for an
   * account with no postings. Spans the all-time sparkline.
   */
  first_activity: IsoDate | null,
  /**
   * Whether an archived sub-account shapes any amount here, the real
   * balance included: it held a balance in the commodity at the window
   * start, or moved some within the window. `false` without sub-accounts.
   */
  includes_archived: boolean,
};

/** One account's net movement. */
export type AccountTotal = {
  /** The account path. */
  account: string,
  /**
   * One amount per commodity in first-seen order; empty when the legs net
   * to zero.
   */
  amounts: Array<Amount>,
};

/** The five canonical account types in double-entry accounting. */
export type AccountType = "Asset" | "Liability" | "Equity" | "Income" | "Expense";

/**
 * An account's acquisition record, which marks it as a physical asset.
 *
 * On a write it replaces the whole record: a `None` field clears it.
 */
export type AcquisitionDto = {
  /** Date the asset was acquired. */
  date: IsoDate | null,
  /** Cost of acquisition, in the currency it was paid in. */
  cost: Amount | null,
  /** Depreciation method. */
  depreciation_policy: DepreciationPolicyDto | null,
};

/** Arguments for the `amend_budget` command. */
export type AmendBudgetArgs = {
  /** Budget ID. */
  budget_id: string,
  /** Date whose governing revision is amended. */
  as_of: IsoDate,
  /** The changes. */
  patch: BudgetPatch,
};

/** Arguments for the `amend_transaction` command. */
export type AmendTransactionArgs = {
  /** The transaction to change. */
  target: TransactionTarget,
  /** Changes to the transaction itself. */
  changes: TransactionChanges,
  /**
   * Changes to its postings, applied in order. Each selector reads the
   * postings as stored, and one posting may be named once.
   */
  postings: Array<PostingStep>,
};

/** What `amend_transaction` wrote. */
export type AmendedTransaction = {
  /** The transaction as stored. */
  transaction: Transaction,
  /** The tag paths the call created, sorted. */
  created_tags: Array<string>,
};

/** One scheduled loan repayment. */
export type AmortizationPayment = {
  /** Sequential payment number, starting at 1. */
  payment_number: number,
  /** Due date. */
  date: IsoDate,
  /** Principal and interest together. */
  total_payment: DecimalString,
  /** Principal portion. */
  principal: DecimalString,
  /** Interest portion. */
  interest: DecimalString,
  /** Principal left after this payment. */
  remaining_balance: DecimalString,
};

/** A loan's repayments, in the loan's commodity. */
export type AmortizationSchedule = {
  /** Commodity code of every figure in `rows`. */
  commodity: string,
  /** The repayments, in order. */
  rows: Array<AmortizationPayment>,
};

/** Arguments for the `amortization_schedule` command. */
export type AmortizationScheduleArgs = {
  /** The account whose loan to schedule. */
  account: string,
};

/**
 * A monetary amount at the API boundary: a decimal value plus a currency code.
 *
 * `value` carries arbitrary precision and its own scale (e.g. `10.50` keeps
 * two fraction digits); it serializes as a string via `rust_decimal`'s
 * `serde-with-str`. `currency_code` is the ISO 4217 code (or informal crypto
 * code, e.g. `"BTC"`). Positive = credit, negative = debit.
 */
export type Amount = {
  /** The decimal value. Positive = credit; negative = debit. */
  value: DecimalString,
  /** ISO 4217 code or informal code (e.g. `"BTC"`). */
  currency_code: string,
};

/** What an apply does with one transaction. */
export type ApplyAction = "edit" | "create" | "delete" | "skip" | "refused";

/** What an apply did with one transaction of the file. */
export type ApplyLine = {
  /** What happened to it. */
  action: ApplyAction,
  /** The transaction's handle in the export; a new transaction has none. */
  handle: string | null,
  /** The date the file states. */
  date: IsoDate,
  /** The description the file states. */
  description: string,
  /** Why, for a skip or a refusal. */
  reason: string | null,
};

/**
 * What applying an edited export did, or would do, from the
 * `apply_transactions` command.
 */
export type ApplyReport = {
  /** The import batch holding what was written; `None` when nothing was. */
  batch_id: string | null,
  /** One line per transaction in the file, in file order. */
  lines: Array<ApplyLine>,
  /** How many transactions met each fate. */
  totals: ApplyTotals,
};

/** How many transactions of a file met each fate. */
export type ApplyTotals = {
  /** Transactions edited. */
  edited: number,
  /** Transactions created. */
  created: number,
  /** Transactions deleted. */
  deleted: number,
  /** Transactions left as they are. */
  skipped: number,
  /** Transactions refused. */
  refused: number,
};

/** Arguments for the `apply_transactions` command. */
export type ApplyTransactionsArgs = {
  /** What messages call the file. It names no file on the server. */
  file_name: string,
  /** The text of the edited working export. */
  contents: string,
  /** The sidecar text the export came with. */
  sidecar: string,
  /** Report what would happen, writing nothing. */
  dry_run: boolean,
  /**
   * Flag each edited or created transaction for review. Otherwise an edited
   * one keeps its review state and a created one is unreconciled.
   */
  flag: boolean,
};

/** Arguments for the `archive_account` command. */
export type ArchiveAccountArgs = {
  /** Account ID. */
  id: string,
  /** Archive the active descendants too, rather than refusing. */
  cascade: boolean,
};

/** Arguments for the `archive_budget` command. */
export type ArchiveBudgetArgs = {
  /** Budget ID. */
  budget_id: string,
};

/** What archiving an account would do, for the confirmation dialog. */
export type ArchivePreviewDto = {
  /**
   * The active descendants a cascading archive would also archive,
   * ordered by path. `AccountRef::name` carries the full path.
   */
  cascade: Array<AccountRef>,
  /** Whether the account has no closing date. */
  no_close_date: boolean,
};

/** An entry in the transaction audit log. */
export type AuditEntry = {
  /** Instant this audit event occurred. */
  time: IsoTimestamp,
  /** Event kind, e.g. `"import"`, `"autocat"`, `"user"`. */
  kind: string,
  /** Human-readable message. */
  message: string,
};

/** The answer to `GET /auth/me`. */
export type AuthInfo = {
  /** Whether the server signs people in. */
  enabled: boolean,
  /** The display name of who is signed in; `null` when `enabled` is false. */
  user: string | null,
};

/** Metadata about a single backup file, for display in the UI. */
export type BackupInfo = {
  /** The backup's file name; `delete_backup` takes it. */
  file_name: string,
  /** Absolute path to the backup file. */
  path: string,
  /** `"manual"`, `"pre-migration"`, `"pre-import"`, `"pre-discard"` or `"pre-restore"`. */
  kind: string,
  /** Creation timestamp, `"YYYY-MM-DDTHH:MM:SS"`. */
  created_at: string,
  /** File size in bytes. */
  size_bytes: number,
};

/** Editable backup/rotation settings surface. */
export type BackupSettings = {
  /** Backup directory override, or `None` for the default. */
  dir: string | null,
  /** "Keep N newest" retention limit. */
  retain_count: number | null,
  /** "Keep newer than N days" retention limit. */
  retain_days: number | null,
  /** Whether automatic pre-migration snapshots are enabled. */
  auto_pre_migration: boolean,
};

/** What comparing one series' printed balances with the ledger found. */
export type BalanceCheckInfo = {
  /** The series account's colon-joined path. */
  account: string,
  /** The commodity code the balances are stated in. */
  commodity: string,
  /** The first date of the series, `YYYY-MM-DD`. */
  from: string,
  /**
   * The last date compared, or the last date of an unchecked series,
   * `YYYY-MM-DD`.
   */
  to: string,
  /** Whether the source and the ledger agreed. */
  status: BalanceCheckStatusInfo,
};

/** The result of comparing one series. */
export type BalanceCheckStatusInfo =
  | { "kind": "agreed" }
  | { "kind": "differs" }
  | { "kind": "unchecked",
    /** Why it was not. */
    reason: UncheckedReasonInfo,
  };

/** Arguments for the `preview_discard` and `discard_batch` commands. */
export type BatchArgs = {
  /** The batch's id. */
  batch: string,
};

/** A finished run's tallies. */
export type BatchCounts = {
  /** Transactions created. */
  new_transactions: number,
  /** Legs booked onto transactions an earlier run created. */
  attached_postings: number,
  /** Legs skipped, whatever the cause. */
  skipped_postings: number,
  /** Legs skipped because their account path named no account. */
  unresolved_account_postings: number,
  /**
   * Legs skipped because their commodity code named no registered
   * commodity.
   */
  unresolved_commodity_postings: number,
  /** Legs skipped for any other cause. */
  other_skipped_postings: number,
};

/** Where an import batch stands. */
export type BatchState =
  | { "kind": "complete" }
  | { "kind": "incomplete" }
  | { "kind": "discarded" };

/**
 * Serialisable error type returned by every command.
 *
 * Every payload is owned data, so the type stays `Send + Sync` and
 * serialises cleanly across the API boundary without native-only error sources.
 *
 * On the wire it is `{"kind": "not_found", "detail": "account-001"}`, so a
 * client branches on `kind` without parsing text. [`Error::SignedOut`] has no
 * `detail`.
 */
export type BcError =
  | { "kind": "not_found", "detail": string }
  | { "kind": "validation", "detail": string }
  | { "kind": "conflict", "detail": string }
  | { "kind": "already_archived", "detail": string }
  | { "kind": "already_closed", "detail": string }
  | { "kind": "not_archived", "detail": string }
  | { "kind": "not_closed", "detail": string }
  | { "kind": "preflight", "detail": string }
  | { "kind": "contract_mismatch", "detail": string }
  | { "kind": "internal", "detail": string }
  | { "kind": "query", "detail": Array<QueryProblem> }
  | { "kind": "signed_out" };

/** Arguments for the `book_value` command. */
export type BookValueArgs = {
  /** The account to report on. */
  account: string,
};

/** A budget with one of its revisions. */
export type BudgetInfo = {
  /** Budget ID. */
  id: string,
  /** The account the budget covers, named by its full path. */
  account: AccountRef,
  /**
   * The revision governing the date asked about, or `None` when that date
   * precedes every revision. A command that writes a revision returns the
   * one it wrote.
   */
  governing: BudgetRevisionView | null,
};

/** What a budget's target is for, which decides whether overshooting is good. */
export type BudgetIntent = "limit" | "goal" | "estimate";

/** The complete budget page data for one display window. */
export type BudgetOverview = {
  /** Header figures. */
  summary: BudgetSummary,
  /** Type root rows. */
  nodes: Array<BudgetTreeNode>,
  /**
   * Fraction of the window elapsed by the end of today; `None` for a
   * window that has not started.
   */
  elapsed_fraction: DecimalString | null,
};

/**
 * A set of changes to one budget revision; an absent field is left unchanged.
 *
 * A field that can be cleared, a double option in Rust, is `null` on the wire
 * to clear it.
 */
export type BudgetPatch = {
  /** New display name; `null` clears it. */
  name?: string | null,
  /** New target; `null` makes the budget tracking-only. */
  target?: BudgetTargetText | null,
  /** New rollover policy. */
  rollover?: RolloverPolicy,
  /** New intent. */
  intent?: BudgetIntent,
};

/**
 * One revision in a budget's timeline, as seen against a display window.
 *
 * A revision governs `[effective_from, reign_end)` (open-ended for the latest
 * revision). `window_overlap` is `Some` when that reign intersects the display
 * window — `covers_full_window` distinguishes a revision governing the whole
 * window from one governing only a sub-range; `None` means it is inactive in
 * the current window.
 */
export type BudgetRevisionView = {
  /** Revision identifier (`BudgetRevisionId`). */
  id: string,
  /** Exact stored date this revision takes effect. */
  effective_from: IsoDate,
  /** The next revision's `effective_from`, or `None` for the latest revision. */
  reign_end: IsoDate | null,
  /** Display label; `None` falls back to the account name. */
  name: string | null,
  /** Per-period target, or `None` for tracking-only. */
  target: Amount | null,
  /**
   * Source expression the target was evaluated from, or `None` for a
   * literal target.
   */
  target_expr: string | null,
  /** What the target is for. */
  intent: BudgetIntent,
  /** `true` when the target's sign differs from an adjacent revision's. */
  sign_flip: boolean,
  /** Recurrence period. */
  period: Period,
  /** Compact period label, e.g. `"weekly"`. */
  period_label: string,
  /** Rollover policy. */
  rollover: RolloverPolicy,
  /** Tag filter, or `None` if unfiltered. */
  tag_filter: TagInfo | null,
  /**
   * Overlap of this revision's reign with the display window; `None` in a
   * reply without one.
   */
  window_overlap: WindowOverlap | null,
};

/** One transaction behind a budget tree row. */
export type BudgetRowTransaction = {
  /** The transaction. */
  transaction: Transaction,
  /**
   * Label of the budget its posting landed in beneath the row, or `None`
   * when the row owns the posting itself.
   */
  bucket: string | null,
  /**
   * `true` when a posting of this transaction counts in two budgets
   * neither of whose rows nests the other.
   */
  double_counted: boolean,
  /** IDs of the postings the row counted. */
  counted: Array<string>,
  /**
   * The counted postings' valued sum in the row's commodity, or `None` when
   * none valued or they span commodities.
   */
  contribution: Amount | null,
  /** Native amounts of counted postings that could not be valued. */
  unvalued: Array<Amount>,
};

/** Arguments for the `budget_status` command. */
export type BudgetStatusArgs = {
  /** Date whose period each budget reports. */
  as_of: IsoDate,
};

/**
 * One budget's figures over its own period, from the `budget_status` command.
 *
 * Figures are in `commodity`, except as `mixed` rows note.
 */
export type BudgetStatusRow = {
  /** The budget, with the revision governing the date asked about. */
  budget: BudgetInfo,
  /**
   * First day of the budget's period. Equals `window_end` when no revision
   * governs the date asked about.
   */
  window_start: IsoDate,
  /** Exclusive end of the budget's period. */
  window_end: IsoDate,
  /**
   * Commodity of the figures. `None` when it cannot be determined, or when
   * `mixed`.
   */
  commodity: string | null,
  /** Target for the window. Zero when `mixed`. */
  allocated: DecimalString,
  /** Total of the matched postings. Zero when `mixed`. */
  actuals: DecimalString,
  /**
   * Balance carried into the window's first period, in that period's
   * commodity. It stays set when `mixed`.
   */
  rollover: DecimalString,
  /** `allocated + rollover - actuals`. Zero when `mixed`. */
  available: DecimalString,
  /**
   * The window's periods target two or more commodities, so the zero
   * figures are placeholders.
   */
  mixed: boolean,
  /**
   * Amounts no figure counts because they could not be valued in
   * `commodity`, one per commodity.
   */
  unvalued: Array<Amount>,
};

/** Header figures for the budget page. */
export type BudgetSummary = {
  /** Budget and unallocated rows with a red verdict. */
  red: number,
  /** Budget and unallocated rows with a warn verdict. */
  warn: number,
  /** Budget and unallocated rows with a green verdict. */
  green: number,
  /**
   * Unbudgeted total per type root and currency with a non-zero total, as
   * the root's name and the total. Ordered by name, then currency code, so
   * one root's entries sit together.
   */
  unbudgeted: Array<[string, Amount]>,
  /**
   * `true` when any row has unvalued spend. A flag rather than a sum:
   * rows can target different commodities, so the amounts live on each
   * row's `unvalued`.
   */
  has_unvalued: boolean,
};

/** A budget target as typed. */
export type BudgetTargetText = {
  /** A decimal number, or an expression such as `(30.00 / 4)`. */
  text: string,
  /** The target's commodity code. */
  currency_code: string,
};

/**
 * One row in the budget tree returned by `get_budget_overview`.
 *
 * Rows nest by account, then by budget; a row's children sum to its
 * `actual` unless a posting beneath counts in two of them
 * (`double_counted`).
 */
export type BudgetTreeNode = {
  /**
   * Budget id, or a synthetic id for account and leftover rows
   * (`acct:{account_id}`, `unalloc:{budget_id}`, `unbud:{account_id}`).
   */
  id: string,
  /** What the row stands for. */
  kind: RowKind,
  /** Anchoring account. */
  account_id: string,
  /** Budget name, account leaf name, tag path, or leftover label. */
  label: string,
  /** Tag of a filtered budget. */
  tag_filter: TagInfo | null,
  /**
   * Row total; children sum to it per currency. A budget or unallocated
   * row holds one amount. An unbudgeted row holds its non-zero totals per
   * currency. An account row holds one total per currency its children
   * carry, zeros included, so it lists two or more exactly when its
   * children span currencies. `None` when no commodity is known, every
   * unbudgeted total is zero, or a mixed window cleared the row.
   */
  actual: Figure | null,
  /**
   * Window-effective target. `None` for unbudgeted and tracking-only rows,
   * and for account rows whose budgets disagree.
   */
  target: Amount | null,
  /** The governing revision's target expression, if any. */
  target_expr: string | null,
  /** The budget's intent. `None` for account and unbudgeted rows. */
  intent: BudgetIntent | null,
  /** The intent a new revision on this row's account starts with. */
  default_intent: BudgetIntent,
  /**
   * Bar segment: spend claimed by sub-budgets, or by the budget itself.
   * Every segment is zero when the actuals beneath span currencies.
   */
  claimed: DecimalString,
  /** Bar segment: envelope-owned spend under this row. */
  unallocated: DecimalString,
  /** Bar segment: unbudgeted spend under this row. */
  unbudgeted: DecimalString,
  /** Traffic light against the paced target; `None` is neutral. */
  verdict: Verdict | null,
  /** Worst verdict among every row beneath this one. */
  worst_descendant: Verdict | null,
  /**
   * The aggregate rule did not apply: the budgets beneath differ in
   * intent, target sign or commodity, the actuals span commodities, or
   * the window's periods of a budget at or beneath the row target two or
   * more commodities. In the last case the row has no actual, target,
   * verdict or bar segments.
   */
  mixed: boolean,
  /** A posting beneath counts in two of this row's children. */
  double_counted: boolean,
  /** The envelope's sub-budget targets exceed its own. */
  over_allocated: boolean,
  /** A revision of this budget flips sign against a neighbour. */
  sign_flip: boolean,
  /** Native period label, e.g. `"monthly"`. */
  native_period_label: string,
  /** `true` when the budget's native period differs from the display window. */
  has_mixed_period: boolean,
  /** Rows nested under this one. */
  children: Array<BudgetTreeNode>,
  /**
   * Spend that could not be valued in the row's commodity, per
   * commodity, across the display window and the carry chain behind its
   * rollover. Empty when every posting counted.
   */
  unvalued: Array<Amount>,
};

/** A commodity's currency markers. */
export type CatalogCommodity = {
  /** The canonical code. */
  code: string,
  /** The display symbol. */
  symbol: string | null,
  /** Further exact-match markers. */
  aliases: Array<string>,
};

/** A registered metadata key. */
export type CatalogKey = {
  /** The normalised (lowercase) key. */
  key: string,
  /** Its registered type. */
  ty: MetaTypeDto,
  /** How many stored values disagree with `ty`. */
  mismatched: number,
};

/** An account or tag: its id and path segments from the root. */
export type CatalogPath = {
  /** The account or tag id. */
  id: string,
  /** The path from the root, one segment per level. */
  path: Array<string>,
};

/**
 * Postings totalled by account over a window and rolled up the account tree,
 * from the `category_report` command.
 *
 * Amounts are at full precision. A posting in a commodity other than the
 * report's is excluded and counted, never converted.
 */
export type CategoryReport = {
  /** First day of the window. */
  start: IsoDate,
  /** Exclusive end of the window. */
  end: IsoDate,
  /**
   * One row per account with activity and per ancestor of one, each parent
   * before its children.
   */
  rows: Array<CategoryRow>,
  /** Sum of every counted posting. Its commodity is the report's. */
  total: Amount,
  /**
   * Matched postings whose value is not, or not wholly, in `rows`, because
   * it is in another commodity or could not be computed.
   */
  excluded_postings: number,
  /**
   * Transactions with more than one posting without an amount. Those
   * postings are left out of `rows` and of `excluded_postings`.
   */
  ambiguous_transactions: number,
};

/** Arguments for the `category_report` command. */
export type CategoryReportArgs = {
  /** First day of the window. */
  start: IsoDate,
  /** Exclusive end of the window. */
  end: IsoDate,
  /**
   * Accounts to report on, each with its descendants, named by ID or colon
   * path. Empty reports on every account.
   */
  accounts: Array<string>,
  /**
   * Tags to report on, named by colon path; a posting with any of them
   * counts. Empty applies no tag filter.
   */
  tags: Array<string>,
  /**
   * Commodity to report in, as typed. `None` takes the `display-commodity`
   * setting.
   */
  commodity: string | null,
};

/** One account's figures in a category report. */
export type CategoryRow = {
  /** The account, named by its full path. */
  account: AccountRef,
  /** Depth in the account tree; a root is at zero. */
  depth: number,
  /** Sum of the account's own postings. */
  own: Amount,
  /** `own` plus the same for every descendant. */
  rolled_up: Amount,
};

/** Legs charged to one skip cause. */
export type CauseCount = {
  /** The cause's lower-case label, e.g. `unresolved account`. */
  cause: string,
  /** Legs charged to it. */
  postings: number,
};

/** Arguments for the `close_account` command. */
export type CloseAccountArgs = {
  /** Account ID. */
  id: string,
  /** The closing date. */
  on: IsoDate,
  /** Close the open descendants too, rather than refusing. */
  cascade: boolean,
};

/**
 * What closing an account would do, for the confirmation dialog.
 *
 * The write command enforces every rule itself; this only informs.
 */
export type ClosePreviewDto = {
  /**
   * The open descendants a cascading close would also close, ordered by
   * path. `AccountRef::name` carries the full path.
   */
  cascade: Array<AccountRef>,
  /**
   * Each account's balance as of the close date: the account first, then
   * the cascade accounts in order. An account that holds nothing is left
   * out.
   */
  balances: Array<[AccountRef, Array<Amount>]>,
  /** Postings dated after the close date on the account and its cascade. */
  postings_after: number,
};

/** Arguments for the `commit_import` command. */
export type CommitImportArgs = {
  /** The profile's unique name. */
  profile: string,
  /**
   * The fingerprint its preview reported; a source that now parses
   * differently refuses the commit.
   */
  fingerprint: string,
};

/** What `commit_import` produced. */
export type CommitResult =
  | { "kind": "imported" } & ImportResult
  | { "kind": "changed" } & ImportPreview
  | { "kind": "failed" } & ImportFailure;

/** A registered commodity/currency. */
export type CommodityInfo = {
  /** Stable commodity id. */
  id: string,
  /** Canonical code (e.g. `"AUD"`). */
  code: string,
  /** Display symbol, if recorded. */
  symbol: string | null,
  /** Alternate input markers (e.g. `["AU$"]`). */
  aliases: Array<string>,
  /** Minor-unit digits shown when formatting (e.g. `2`, `0`, `8`). */
  decimals: number,
  /** Whether this is an ISO 4217 currency (drives `Intl.NumberFormat` style). */
  is_iso: boolean,
  /** Whether the symbol follows the amount (ignored for ISO currencies). */
  symbol_after: boolean,
  /** Full name (e.g. `"Australian Dollar"`), if recorded. */
  name: string | null,
  /** Exchange or market where it trades (e.g. `"NASDAQ"`), if recorded. */
  exchange: string | null,
  /** Free-text description, if recorded. */
  description: string | null,
  /** First date on which it is valid, if bounded. */
  active_from: IsoDate | null,
  /** Last date on which it is valid, if bounded. */
  active_until: IsoDate | null,
};

/**
 * A set of changes to one commodity; an absent field is left unchanged.
 *
 * A field that can be cleared, a double option in Rust, is `null` on the wire
 * to clear it. The code never changes.
 */
export type CommodityPatch = {
  /** New full name; `null` clears it. */
  name?: string | null,
  /** New display symbol; `null` clears it. */
  symbol?: string | null,
  /** New exchange or market; `null` clears it. */
  exchange?: string | null,
  /** New description; `null` clears it. */
  description?: string | null,
  /** Input markers to add. One the commodity already has is refused. */
  add_aliases?: Array<string>,
  /** Input markers to remove. One the commodity does not have is refused. */
  remove_aliases?: Array<string>,
  /** New minor-unit digit count. */
  decimals?: number,
  /** Whether this is an ISO 4217 currency. */
  is_iso?: boolean,
  /** Whether the symbol follows the amount. */
  symbol_after?: boolean,
  /** New first valid date; `null` clears it. */
  active_from?: IsoDate | null,
  /** New last valid date; `null` clears it. */
  active_until?: IsoDate | null,
};

/**
 * How often a loan's interest compounds, matching
 * `bc_models::CompoundingFrequency` 1:1.
 */
export type CompoundingFrequency = "daily" | "monthly";

/**
 * A posting's cost basis: the lot it was acquired into.
 *
 * Mirrors `bc_models::Cost`. The basis is the only required part; the lot
 * date and label are Beancount's optional lot identifiers.
 */
export type Cost = {
  /** `{105 AUD}` (per unit) or `{{210 AUD}}` (total). */
  basis: Quote,
  /** Lot date, if stated. */
  date: IsoDate | null,
  /** Lot label, if stated. */
  label: string | null,
};

/** Arguments for the `create_account` command. */
export type CreateAccountArgs = {
  /** Display name. */
  name: string,
  /** Parent account ID, or `None` for a root. */
  parent_id: string | null,
  /** Account type; a child must match its parent's. */
  account_type: AccountType,
  /** Free-text description. */
  description: string | null,
  /** Allowed commodity codes, in order; the first is the display default. */
  commodity_codes: Array<string>,
  /** Tag IDs to attach. */
  tag_ids: Array<string>,
  /** Date the account opened, or `None` to leave it undeclared. */
  opened_on: IsoDate | null,
  /** Acquisition record, for an account that tracks a physical asset. */
  acquisition: AcquisitionDto | null,
};

/** Arguments for the `create_account_path` command. */
export type CreateAccountPathArgs = {
  /** Colon path of the account, such as `Assets:Bank:Checking`. */
  path: string,
  /**
   * Account type, or `None` to take the root's. A new root's type follows
   * from its name: Assets, Liabilities, Equity, Income or Expenses.
   */
  account_type: AccountType | null,
  /** Free-text description. */
  description: string | null,
  /** Colon paths of existing tags to attach. */
  tags: Array<string>,
  /** Date the account opened, or `None` to leave it undeclared. */
  opened_on: IsoDate | null,
  /** Acquisition record, for an account that tracks a physical asset. */
  acquisition: AcquisitionDto | null,
};

/** Arguments for the `create_budget` command. */
export type CreateBudgetArgs = {
  /** Account the budget covers. */
  account_id: string,
  /** First revision's start. */
  effective_from: IsoDate,
  /** Display name. */
  name: string | null,
  /** Target expression. */
  target: string | null,
  /** Target currency. */
  target_currency: string | null,
  /** Spend or save intent. */
  intent: BudgetIntent | null,
  /** Budget period. */
  period: Period,
  /** Rollover policy. */
  rollover: RolloverPolicy,
  /** Tag filter, or `None` if unfiltered; only the ID is read. */
  tag_filter: TagInfo | null,
};

/** Arguments for the `create_currency` command. */
export type CreateCurrencyArgs = {
  /** The commodity to create. */
  info: CommodityInfo,
};

/** Arguments for the `create_import_profile` command. */
export type CreateImportProfileArgs = {
  /** Unique name for the profile. */
  name: string,
  /** Name of the importer that reads the profile's sources, such as `csv`. */
  importer: string,
  /**
   * The importer's configuration: an object with at least one key.
   *
   * A number crosses as JSON, so one that a 64-bit integer or float cannot
   * hold belongs in a string.
   */
  config: Record<string, unknown>,
};

/** Arguments for the `create_report_definition` command. */
export type CreateReportDefinitionArgs = {
  /** Unique name for the definition. */
  name: string,
  /** Name of the report plugin that builds the report. */
  reporter: string,
  /**
   * The plugin's configuration, an object.
   *
   * A number crosses as JSON, so one that a 64-bit integer or float cannot
   * hold belongs in a string.
   */
  config: Record<string, unknown>,
};

/** Arguments for the `create_tag` command. */
export type CreateTagArgs = {
  /** Colon-separated tag path. */
  path: string,
};

/** Arguments for the `create_transaction` command. */
export type CreateTransactionArgs = {
  /** The transaction to create. */
  tx: NewTransaction,
};

/** The account at a path, and what `create_account_path` did to put it there. */
export type CreatedAccounts = {
  /** The account at the path. */
  account: AccountDetail,
  /** Whether the call created `account`; `false` when it already existed. */
  created: boolean,
  /**
   * The missing ancestors the call also created, root first.
   * `AccountRef::name` carries the full path.
   */
  also_created: Array<AccountRef>,
};

/** The answer to `POST /auth/tokens`, which alone holds the token's secret. */
export type CreatedToken = {
  /** The secret, which cannot be read again. */
  token: string,
  /** The token. */
  info: TokenInfo,
};

/** The result of creating a transaction: its ID. */
export type CreatedTransaction = {
  /** The ID assigned to the new transaction. */
  id: string,
};

/**
 * A decimal number as a string, such as `-1234.50`.
 *
 * The brand keeps an arbitrary string, or a `Number()` result, out of a field
 * that holds money. `decimalString` makes one from text.
 */
export type DecimalString = string & { readonly __brand: "DecimalString" };

/** Which declaration a [`DeclaredAccountInfo`] records. */
export type DeclarationKindInfo = { "kind": "open" } | { "kind": "close" };

/**
 * One account open or close a run's declarations applied, or would apply.
 *
 * An `open` is listed when it creates its account or fills an empty opening
 * date, and a `close` when it closes an open account.
 */
export type DeclaredAccountInfo = {
  /** The declared account path. */
  account: string,
  /** Whether the declaration opens or closes the account. */
  kind: DeclarationKindInfo,
  /** The declared date, `YYYY-MM-DD`. */
  date: string,
};

/** Arguments for the `delete_backup` command. */
export type DeleteBackupArgs = {
  /** The backup's file name, as `list_backups` reports it. */
  file_name: string,
};

/** Arguments for the `delete_currency` command. */
export type DeleteCurrencyArgs = {
  /** Commodity ID. */
  id: string,
};

/** Arguments for the `delete_import_profile` command. */
export type DeleteImportProfileArgs = {
  /** The profile's name. */
  name: string,
};

/** Arguments for the `delete_metadata_key` command. */
export type DeleteMetadataKeyArgs = {
  /** The key to delete. */
  key: string,
  /** Delete the entries stored under it too, rather than refusing. */
  force: boolean,
};

/** What a transaction delete did to the transaction's import provenance. */
export type DeleteOutcome = {
  /** Imported legs whose references were kept, so a re-import skips them. */
  references_kept: number,
  /**
   * Imported legs whose references were dropped, so a re-import offers
   * them again.
   */
  references_forgotten: number,
  /** Reversals of the transaction, deleted with it. */
  reversals_deleted: number,
};

/** Arguments for the `delete_tag` command. */
export type DeleteTagArgs = {
  /** Tag ID. */
  id: string,
};

/** Arguments for the `delete_transaction` command. */
export type DeleteTransactionArgs = {
  /** Transaction ID. */
  id: string,
  /** Drop the import provenance too, so a re-import offers the rows again. */
  forget_provenance: boolean,
};

/**
 * An asset's depreciation method, matching
 * `bc_models::DepreciationPolicy` 1:1.
 */
export type DepreciationPolicyDto =
  | { "type": "none" }
  | { "type": "straight_line",
    /** Annual rate as a fraction, e.g. `0.25` for 25 % a year. */
    annual_rate: DecimalString,
  }
  | { "type": "declining_balance",
    /** Annual rate as a fraction, e.g. `0.40` for 40 % a year. */
    annual_rate: DecimalString,
  };

/** The body of `POST /auth/device/{code}`. */
export type DeviceAnswer = {
  /** Whether the computer may sign in as the person who answers. */
  approve: boolean,
};

/**
 * The answer to `POST /auth/device`: how to approve the login and collect its
 * token, within 10 minutes.
 */
export type DeviceCode = {
  /** The code that the person enters, such as `WDJB-MJHT`. */
  user_code: string,
  /** The page to enter it on. */
  verify_url: string,
  /** The secret that the computer polls with, which nobody else may see. */
  poll_secret: string,
  /** Seconds to wait between polls. */
  interval_secs: number,
};

/**
 * The answer to `POST /auth/device/poll`.
 *
 * `Denied` and `Approved` are each given once. The login is then over, and a
 * later poll gets `Expired`.
 */
export type DevicePoll =
  | { "status": "pending" }
  | { "status": "denied" }
  | { "status": "expired" }
  | { "status": "approved",
    /** The new login token's secret, which cannot be read again. */
    token: string,
    /** The display name of who approved it. */
    user: string,
  };

/** The answer to `GET /auth/device/{code}`: which computer asks to sign in. */
export type DeviceRequest = {
  /** The name the computer gave itself. */
  host: string,
  /** The IP address the request came from, or `unknown`. */
  address: string,
};

/** The body of `POST /auth/device`, with which a computer asks to sign in. */
export type DeviceStart = {
  /**
   * The computer's name, which becomes its token's. It is cleaned as a
   * [`NewToken`]'s is, and an empty one becomes `unnamed computer`.
   */
  host: string,
};

/** One leg or row a run cannot persist, and why. */
export type DiagnosticInfo = {
  /** Where the source says it came from. */
  location: string,
  /** The skip cause's label. */
  cause: string,
  /** The offending path, code or conflict. */
  detail: string,
};

/** What a discard removed, kept or detached. */
export type DiscardCounts = {
  /** Postings deleted because the run had created them. */
  removed_postings: number,
  /** Transactions deleted because the discard left them with no postings. */
  removed_transactions: number,
  /** References removed from postings the run adopted; those postings stay. */
  detached_adopted: number,
  /** Tombstoned references removed, freeing their slots. */
  freed_tombstones: number,
  /** Other batches' references that went with a deleted transaction. */
  other_batch_references_removed: number,
  /** Other batches' references left naming a deleted posting, as tombstones. */
  other_batch_references_tombstoned: number,
  /** Removed postings the user had edited. */
  edited_postings: number,
  /** Removed postings in a reconciled transaction. */
  reconciled_postings: number,
  /** Removed postings in a flagged transaction. */
  flagged_postings: number,
  /** Tags the run created that nothing else names, deleted. */
  removed_tags: number,
  /** Tags the run created that something else now names, kept. */
  kept_tags: number,
  /** Accounts the run created that nothing else names, deleted. */
  removed_accounts: number,
  /** Accounts the run created that something else now names, kept. */
  kept_accounts: number,
  /** Fields the run filled on existing accounts, cleared back to empty. */
  reverted_fields: number,
  /**
   * Transactions the run edited and nobody changed since, restored to
   * their state before it.
   */
  reverted_edits: number,
  /** Transactions the run edited that have changed since, left as they are. */
  kept_edits: number,
  /** Postings the run added to the kept edits, which stay with them. */
  kept_added_postings: number,
  /** Transactions the run deleted, restored. */
  restored_transactions: number,
};

/**
 * A later batch that owns legs on a batch's transactions, blocking its
 * discard.
 */
export type DiscardDependant = {
  /** The later batch's id. */
  batch_id: string,
  /** Its importer. */
  importer: string,
  /** When it started, RFC 3339. */
  started_at: string,
  /**
   * Live postings it owns on the blocked batch's transactions; zero when
   * it only edited or deleted them.
   */
  postings: number,
  /** Distinct transactions of the blocked batch that it owns those legs on. */
  transactions: number,
  /** Distinct transactions of the blocked batch that it edited or deleted. */
  edited: number,
};

/** A discard as the history keeps it. */
export type DiscardInfo = {
  /** What the discard did. */
  counts: DiscardCounts,
  /** When it happened, RFC 3339. */
  discarded_at: string,
  /** The pre-discard snapshot's path, or `None` when none was taken. */
  snapshot: string | null,
};

/** What discarding a batch would do, computed in a rolled-back transaction. */
export type DiscardPreview =
  | { "kind": "ready",
    /** What it would do. */
    counts: DiscardCounts,
    /** Whether `backup.auto-pre-discard` will snapshot first. */
    snapshot_planned: boolean,
  }
  | { "kind": "blocked",
    /** Those batches, newest first. */
    dependants: Array<DiscardDependant>,
  };

/**
 * A single posting in an [`EditTransaction`].
 *
 * `id` identifies an existing posting to update in place; `None` adds a new leg.
 */
export type EditPosting = {
  /** Existing posting ID, or `None` for a newly added leg. */
  id: string | null,
  /** Account this posting hits. */
  account_id: string,
  /** Posting amount, or `None` if elided (inferred to balance). */
  amount: Amount | null,
  /**
   * Typed key-value metadata in display order; replaces the stored list on
   * save. Each entry's [`MetaEntryDto::mismatched`] is ignored: the backend
   * derives it against the key's registered type.
   */
  metadata: Array<MetaEntryDto>,
  /** Tags to attach; only each tag's ID is read. */
  tags: Array<TagInfo>,
  /** Accrual spread start (inclusive), or `None`. */
  spread_from: IsoDate | null,
  /** Accrual spread end (inclusive, the last day), or `None`. */
  spread_until: IsoDate | null,
  /** Price annotation (`@` per unit, `@@` total), or `None`. */
  price: Quote | null,
  /** Cost basis (`{}` per unit, `{{}}` total), or `None`. */
  cost: Cost | null,
};

/**
 * The desired state for editing an existing transaction.
 *
 * The backend diffs this against the stored state to record decomposed
 * semantic events, then rewrites the projection.
 */
export type EditTransaction = {
  /** ID of the transaction being edited. */
  id: string,
  /** Transaction date. */
  date: IsoDate,
  /** Free-text description. */
  description: string,
  /**
   * Typed key-value metadata in display order; replaces the stored list on
   * save. Each entry's [`MetaEntryDto::mismatched`] is ignored: the backend
   * derives it against the key's registered type.
   */
  metadata: Array<MetaEntryDto>,
  /** Reconciliation status (read-only in the editor, echoed back unchanged). */
  reconciliation: Reconciliation,
  /** Transaction-level tags; only each tag's ID is read. */
  tags: Array<TagInfo>,
  /** All postings in display order. */
  postings: Array<EditPosting>,
};

/** Arguments for the `edit_transaction` command. */
export type EditTransactionArgs = {
  /** The desired state. */
  tx: EditTransaction,
  /** The transaction as the editor loaded it. */
  base: EditTransaction,
};

/** The date `resolve_effective_date` settled on. */
export type EffectiveDate = IsoDate;

/** Arguments for the `export_ledger` command. */
export type ExportLedgerArgs = {
  /** The name of a loaded exporter plugin, such as `beancount`. */
  format: string,
  /** How much bookkeeping to export. */
  level: ExportLevel,
  /** First day to export; `None` for no lower bound. */
  from: IsoDate | null,
  /** Exclusive end; `None` for no upper bound. */
  until: IsoDate | null,
  /** Query text a transaction must match; `None` matches every one. */
  query: string | null,
};

/** How much bookkeeping an export carries. */
export type ExportLevel = "working" | "archive";

/** One exported file. */
export type ExportedFile = {
  /**
   * Where the file belongs under the output directory, with `/` between its
   * parts. A client checks that it stays there.
   */
  path: string,
  /** The file's text. */
  contents: string,
};

/** The files of an export, from the `export_ledger` command. */
export type ExportedLedger = {
  /** How many transactions the files hold. */
  transactions: number,
  /** The files. A working export has one. */
  files: Array<ExportedFile>,
  /**
   * The text `apply_transactions` needs beside the edited file; `None` for
   * an archive.
   */
  sidecar: string | null,
};

/** The step at which a profile's run stopped. */
export type FailureStageInfo =
  | { "kind": "unknown_importer" }
  | { "kind": "importer" }
  | { "kind": "engine" }
  | { "kind": "source_changed" };

/**
 * A row's total: one amount, or the totals of several commodities.
 *
 * Serializes as a list of amounts. A figure holds at least one amount,
 * ordered by currency code with no code twice; deserializing a list that
 * breaks this fails. Any amount may be zero: an account row keeps a zero
 * total for each currency beneath it, so a row spanning currencies always
 * lists two or more.
 */
export type Figure = Array<Amount>;

/**
 * The global transaction filter: query text in the transaction query language
 * plus the page's date window. The server parses and resolves the text, so
 * grammar extensions never change this type.
 */
export type Filter = {
  /** The query text; blank matches everything. */
  query?: string,
  /**
   * Inclusive lower bound of the page's window, joined to the query by `and`.
   * The palette never sets it.
   */
  date_from: IsoDate | null,
  /** Exclusive upper bound of the page's window. */
  date_until: IsoDate | null,
};

/**
 * A matched transaction plus the ids of the legs that satisfied the
 * posting-scoped filter predicates (all legs when the match was
 * transaction-scoped). The whole transaction is always returned; consumers use
 * the matched set to visually distinguish the non-matching legs (e.g. dimming
 * them), never to prune legs.
 */
export type FilteredTransaction = {
  /** The whole matched transaction (never pruned server-side). */
  transaction: Transaction,
  /** Posting ids of the legs that matched the posting-scoped predicates. */
  matched_postings: Array<string>,
};

/** Arguments for the `find_commodity` command. */
export type FindCommodityArgs = {
  /** A commodity's code, symbol or alias. */
  marker: string,
};

/** Arguments for the `get_account_detail` command. */
export type GetAccountDetailArgs = {
  /** Account ID, or colon path such as `Assets:Bank`. */
  id: string,
};

/** Arguments for the `get_account_sparkline` command. */
export type GetAccountSparklineArgs = {
  /** Account ID. */
  account_id: string,
  /** Restrict to one commodity. */
  commodity: string | null,
  /** Include descendant accounts. */
  include_descendants: boolean,
  /** Number of buckets. */
  count: number | null,
  /** Bucket period. */
  period: Period | null,
  /** Last bucket's reference date. */
  as_of: IsoDate | null,
  /** Global transaction filter. */
  filter: Filter | null,
};

/** Arguments for the `get_account_stats` command. */
export type GetAccountStatsArgs = {
  /** Account ID. */
  account_id: string,
  /** Restrict to one commodity. */
  commodity: string | null,
  /** Include descendant accounts. */
  include_descendants: boolean,
  /** Inclusive start; `None` for no lower bound. */
  date_from: IsoDate | null,
  /** Exclusive end; `None` for no upper bound. */
  date_until: IsoDate | null,
  /** Global transaction filter. */
  filter: Filter | null,
};

/** Arguments for the `get_budget_overview` command. */
export type GetBudgetOverviewArgs = {
  /** Display period. */
  period_type: Period,
  /** Display period start. */
  period_start: IsoDate,
  /** Global transaction filter. */
  filter: Filter | null,
};

/** Arguments for the `get_budget_row_transactions` command. */
export type GetBudgetRowTransactionsArgs = {
  /** Budget tree row ID. */
  row_id: string,
  /** Display period. */
  period_type: Period,
  /** Display period start. */
  period_start: IsoDate,
  /** Global transaction filter. */
  filter: Filter | null,
};

/** Arguments for the `get_import_profile` command. */
export type GetImportProfileArgs = {
  /** The profile's name. */
  name: string,
};

/** Arguments for the `get_native_periods` command. */
export type GetNativePeriodsArgs = {
  /** Budget ID. */
  budget_id: string,
  /** Inclusive display start. */
  display_start: IsoDate,
  /** Exclusive display end. */
  display_end: IsoDate,
  /** Global transaction filter. */
  filter: Filter | null,
};

/** Arguments for the `get_transaction` command. */
export type GetTransactionArgs = {
  /** Transaction ID. */
  id: string,
};

/** Arguments for the `get_transaction_audit` command. */
export type GetTransactionAuditArgs = {
  /** Transaction ID. */
  id: string,
};

/** How a holding entered a net-worth total. */
export type HoldingValuation =
  | { "kind": "native" }
  | { "kind": "converted",
    /** The holding's value in the report commodity. */
    amount: Amount,
  }
  | { "kind": "unvalued" };

/** One import batch in the history. */
export type ImportBatchInfo = {
  /** The batch's id. */
  id: string,
  /**
   * The profile's name, or `None` when no profile drove the run or it
   * has since been deleted.
   */
  profile: string | null,
  /** The importer used. */
  importer: string,
  /** When the run started, RFC 3339. */
  started_at: string,
  /** When the run finished, RFC 3339. */
  finished_at: string | null,
  /** Where the batch stands. */
  state: BatchState,
  /** The run's tallies; `None` when it never finished. */
  counts: BatchCounts | null,
  /** The discard's outcome, on a discarded batch. */
  discard: DiscardInfo | null,
};

/**
 * One kind of problem a dry run found, which the user can fix before
 * importing.
 */
export type ImportBlocker = {
  /** The kind of problem. */
  kind: ImportBlockerKind,
  /**
   * One line per problem: `<source>: <reason>`, an account path, a
   * commodity code, or `<cause> ×<legs>`.
   */
  items: Array<string>,
};

/** The kind of problem an [`ImportBlocker`] lists. */
export type ImportBlockerKind =
  | "unreadable_files"
  | "unresolved_account"
  | "unresolved_commodity"
  | "other_skips";

/** Why a profile's run produced nothing, or stopped part-way. */
export type ImportFailure = {
  /** The step that failed. */
  stage: FailureStageInfo,
  /** The underlying error's message. */
  message: string,
  /**
   * The error itself, when the ledger raised it. Unset when the importer
   * is missing, could not read its files, or read a changed source.
   */
  error: BcError | null,
  /**
   * The batch a commit opened before it stopped, holding every row
   * written so far; discarding it undoes them.
   */
  batch_id: string | null,
};

/** What committing a profile would write, computed without writing. */
export type ImportPreview = {
  /** The profile previewed. */
  profile: string,
  /**
   * The parsed source's fingerprint, 16 hex digits; `commit_import`
   * refuses a source that parses to a different one.
   */
  fingerprint: string,
  /**
   * Each source the importer read and how it fared, in read order. A
   * failed source contributes no row, so its rows are missing from every
   * count below.
   */
  sources: Array<SourceOutcomeInfo>,
  /** Transactions the commit would create. */
  new_transactions: number,
  /** Legs it would book onto transactions an earlier run created. */
  attached_postings: number,
  /** Rows whose every resolved leg is already stored. */
  already_imported: number,
  /** Legs it would skip, whatever the cause. */
  skipped_postings: number,
  /** Legs it would skip because their account path names no account. */
  unresolved_account_postings: number,
  /**
   * Legs it would skip because their commodity code names no registered
   * commodity.
   */
  unresolved_commodity_postings: number,
  /** Legs it would skip for any other cause. */
  other_skipped_postings: number,
  /**
   * Legs it would skip because the user deleted them; not part of
   * `skipped_postings`.
   */
  skipped_rejected: number,
  /** Account paths naming no account, each with the legs it costs. */
  unresolved_accounts: Array<UnresolvedItem>,
  /**
   * Commodity codes naming no registered commodity, each with the legs it
   * costs.
   */
  unresolved_commodities: Array<UnresolvedItem>,
  /** Skipped legs by cause, in the cause's declaration order. */
  skips_by_cause: Array<CauseCount>,
  /**
   * Advisory warnings on legs the commit would still write: declaration
   * conflicts and postings into archived accounts. A lower bound; the
   * commit may raise more, such as a date outside an account's life or a
   * commodity outside its list.
   */
  warnings: Array<Warning>,
  /** Account paths the source's declarations would create, sorted. */
  would_create_accounts: Array<string>,
  /**
   * Each account open and close the source's declarations would apply, in
   * application order.
   */
  declared: Array<DeclaredAccountInfo>,
  /** Tag paths the commit would create, sorted. */
  would_create_tags: Array<string>,
  /** Net movement per account, sorted by account path. */
  account_totals: Array<AccountTotal>,
  /** Every parsed row with its fate, in source order. */
  rows: Array<PreviewRow>,
  /**
   * What comparing the source's printed balances with the ledger found,
   * one entry per account and commodity series.
   */
  balance_checks: Array<BalanceCheckInfo>,
  /** Diagnostics whose location matches no row. */
  other_diagnostics: Array<DiagnosticInfo>,
  /**
   * What the run would do with the metadata of rows already imported;
   * `None` when it was not asked to fill any.
   */
  metadata_fill: MetadataFillInfo | null,
};

/** One import profile, as the list shows it. */
export type ImportProfileInfo = {
  /** The profile's ID. */
  id: string,
  /** The profile's unique name. */
  name: string,
  /** The importer the profile names. */
  importer: string,
  /** Whether that importer is loaded. */
  installed: boolean,
  /** The importer configuration, as pretty-printed JSON. */
  config_text: string,
  /** When the profile was created. */
  created_at: IsoTimestamp,
};

/** Every import profile, and whether any importer can read a file. */
export type ImportProfiles = {
  /**
   * Whether `import.documents-root` is set; without it no importer can
   * read a file.
   */
  documents_root_set: boolean,
  /** Every profile, by name. */
  profiles: Array<ImportProfileInfo>,
};

/** What a committed run wrote. */
export type ImportResult = {
  /** The batch recording the run. */
  batch_id: string,
  /**
   * Each source the importer read and how it fared, in read order. The
   * run wrote what parsed; a failed source's rows are missing until a
   * re-run reads it.
   */
  sources: Array<SourceOutcomeInfo>,
  /** Transactions created. */
  new_transactions: number,
  /** Legs booked onto transactions an earlier run created. */
  attached_postings: number,
  /** Legs skipped, whatever the cause. */
  skipped_postings: number,
  /** Legs skipped because their account path named no account. */
  unresolved_account_postings: number,
  /**
   * Legs skipped because their commodity code named no registered
   * commodity.
   */
  unresolved_commodity_postings: number,
  /** Legs skipped for any other cause. */
  other_skipped_postings: number,
  /**
   * Legs skipped because the user deleted them; not part of
   * `skipped_postings`.
   */
  skipped_rejected: number,
  /** Skipped legs by cause, in the cause's declaration order. */
  skips_by_cause: Array<CauseCount>,
  /** Account paths that named no account, sorted. */
  unresolved_accounts: Array<string>,
  /** Commodity codes that named no registered commodity, sorted. */
  unresolved_commodities: Array<string>,
  /** Tag paths the run created, sorted. */
  created_tags: Array<string>,
  /** Account paths the run's declarations created, sorted. */
  created_accounts: Array<string>,
  /**
   * Each account open and close the run's declarations applied, in
   * application order.
   */
  declared: Array<DeclaredAccountInfo>,
  /**
   * What comparing the source's printed balances with the ledger found,
   * one entry per account and commodity series.
   */
  balance_checks: Array<BalanceCheckInfo>,
  /**
   * What the run did with the metadata of rows already imported; `None`
   * when it was not asked to fill any.
   */
  metadata_fill: MetadataFillInfo | null,
  /** The pre-import snapshot's path, when the policy took one. */
  snapshot: string | null,
};

/** A calendar date as an ISO 8601 string, such as `2026-01-31`. */
export type IsoDate = string;

/** An instant as an ISO 8601 string, such as `2026-01-31T09:30:00Z`. */
export type IsoTimestamp = string;

/** What a fill did with one metadata key. */
export type KeyFillInfo = {
  /** The key. */
  key: string,
  /** Transactions that gain it. */
  added: number,
  /** Transactions left alone because they hold it with the row's value. */
  present: number,
  /** Transactions left alone because they hold it with another value. */
  differing: number,
  /** Transactions skipped because an identical row may own the value. */
  ambiguous: number,
  /** Transactions skipped because a merge absorbed the row. */
  merged: number,
  /** Transactions skipped because the key is reserved for export. */
  reserved: number,
};

/** What a commit would do with one leg. */
export type LegFateInfo =
  | { "kind": "new" }
  | { "kind": "stored" }
  | { "kind": "skipped",
    /** The skip cause's label. */
    cause: string,
  }
  | { "kind": "rejected" };

/** Arguments for the `list_budget_revisions` command. */
export type ListBudgetRevisionsArgs = {
  /** Budget ID. */
  budget_id: string,
  /** Inclusive display start. */
  display_start: IsoDate,
  /** Exclusive display end. */
  display_end: IsoDate,
};

/** Arguments for the `list_budgets` command. */
export type ListBudgetsArgs = {
  /** Date each budget's governing revision is read at. */
  as_of: IsoDate,
};

/** Arguments for the `list_rejected_sources` command. */
export type ListRejectedSourcesArgs = {
  /** Restrict to one account, by path or ID; `None` lists every account. */
  account?: string | null,
};

/** Arguments for the `list_statements` command. */
export type ListStatementsArgs = {
  /** The import profile's name. */
  profile: string,
};

/** Arguments for the `merge_transactions` command. */
export type MergeTransactionsArgs = {
  /** Transaction that keeps both legs. */
  survivor: string,
  /** Transaction merged into the survivor. */
  absorbed: string,
  /** Mark the survivor `Flagged`, whatever state the two were in. */
  flag: boolean,
};

/**
 * One metadata key-value pair attached to a transaction or posting.
 *
 * Repeated keys are legal and the list order is the display order, so an entry
 * is identified by its position rather than by its key.
 */
export type MetaEntryDto = {
  /** The key, normalised to lowercase by the backend. */
  key: string,
  /** The value. */
  value: MetaValueDto,
  /**
   * `true` when the stored value did not fit its key's registered type, as
   * of the last write.
   *
   * Badge these entries as needing repair. This is an output only: the
   * backend derives the flag afresh on every write and discards whatever an
   * incoming entry claims, so an entry whose value has been repaired stops
   * being flagged and one sent back flagged does not stay that way.
   */
  mismatched: boolean,
};

/** A registry entry binding a metadata key to its value type. */
export type MetaKeyDefDto = {
  /** The registered key, normalised to lowercase. */
  key: string,
  /** The type every value under this key is coerced towards. */
  ty: MetaTypeDto,
  /**
   * When the key was registered. A key that an editor added has no time until
   * a save registers it.
   */
  created_at: IsoTimestamp | null,
};

/**
 * The type of a metadata value, without the value.
 *
 * Every registered key carries one of these. The serde form (`text`,
 * `number`, …) matches `bc_models::MetaType`'s.
 */
export type MetaTypeDto =
  | "text"
  | "number"
  | "boolean"
  | "date"
  | "timestamp"
  | "amount"
  | "account";

/** One stored value of a text metadata key, and how many entries hold it. */
export type MetaValueCount = {
  /** The value's text. */
  value: string,
  /** How many entries, on transactions and legs, hold it. */
  count: number,
};

/**
 * A typed metadata value.
 *
 * [`Self::Account`] carries the account's id string. Rendering it as a path
 * needs the account tree, which the frontend holds and this crate does not.
 */
export type MetaValueDto =
  | { "text": string }
  | { "number": DecimalString }
  | { "boolean": boolean }
  | { "date": IsoDate }
  | { "timestamp": IsoTimestamp }
  | { "amount": Amount }
  | { "account": string };

/**
 * What a run did, or would do, with the metadata of rows already imported.
 *
 * Every count is a number of transactions. A transaction counts once for each
 * key, its legs included, and one that gains the key anywhere counts as added.
 */
export type MetadataFillInfo = {
  /** Transactions that gain at least one entry. */
  transactions: number,
  /** Of those, the reconciled ones. They stay reconciled. */
  reconciled: number,
  /** What became of each key the rows state, sorted by key. */
  keys: Array<KeyFillInfo>,
};

/** A registered metadata key with the entries stored under it. */
export type MetadataKeyUsage = {
  /** The key, normalised to lowercase. */
  key: string,
  /** The type every value under this key is coerced towards. */
  ty: MetaTypeDto,
  /** When the key was registered. */
  created_at: IsoTimestamp,
  /** The entries stored under it. */
  usage: MetadataUsage,
  /** How many of those entries do not fit the key's type. */
  mismatched: number,
};

/** How many entries a metadata key has on each kind of owner. */
export type MetadataUsage = {
  /** Entries on transactions. */
  transactions: number,
  /** Entries on postings. */
  postings: number,
};

/** Arguments for the `metadata_values` command. */
export type MetadataValuesArgs = {
  /** The text key. */
  key: string,
  /** The text each value must contain, ignoring ASCII case. */
  needle: string,
  /** The most values to return. */
  limit: number,
};

/** One native sub-period row shown when a mixed-period badge is expanded. */
export type NativePeriodRow = {
  /** Human-readable label, e.g. `"w24 · 9–15 Jun"` or `"Oct 2026 (31 of 365 days)"`. */
  label: string,
  /** Start of this native period (inclusive). */
  period_start: IsoDate,
  /** Effective target for the overlap of this native period with the display window. */
  effective_target: Amount | null,
  /**
   * Actual spend within this native period, in the period's own
   * commodity; `None` when the period has no target and no commodity to
   * value its spend against.
   */
  spent: Amount | null,
  /**
   * Spend that could not be valued in the budget commodity, per
   * commodity, within this native period.
   */
  unvalued: Array<Amount>,
  /** Core's verdict for this sub-period, paced to today. */
  verdict: Verdict | null,
};

/**
 * Net worth over the asset and liability accounts, archived included, from
 * the `net_worth` command.
 *
 * `total` counts the holdings already in the report commodity and those a
 * rate converts. Every other holding is in `unvalued`.
 */
export type NetWorth = {
  /** Sum of every valued holding. Its commodity is the report's. */
  total: Amount,
  /**
   * Every holding, by account name and then commodity code. An account
   * holding nothing has one zero row in the report commodity, or no row if
   * it is archived.
   */
  holdings: Array<NetWorthHolding>,
  /**
   * Holdings a rate turned into part of `total`, summed by commodity, each
   * in its own commodity.
   */
  converted: Array<Amount>,
  /** Holdings no rate could value, summed by commodity. Not in `total`. */
  unvalued: Array<Amount>,
};

/** Arguments for the `net_worth` command. */
export type NetWorthArgs = {
  /**
   * Commodity to report in, as typed. `None` takes the `display-commodity`
   * setting.
   */
  commodity: string | null,
};

/** An account's balance in one commodity, and how it entered the total. */
export type NetWorthHolding = {
  /** The account, named by its full path. */
  account: AccountRef,
  /** Whether the account is archived. */
  archived: boolean,
  /** The balance in its own commodity. */
  balance: Amount,
  /** Whether, and how, `balance` reached the total. */
  valuation: HoldingValuation,
};

/**
 * The user-supplied fields for a new posting leg.
 *
 * Omits `account_path` (derived by the backend from the account record).
 */
export type NewPosting = {
  /** Account ID — must reference an existing active account. */
  account_id: string,
  /** Posting amount. `None` when the amount should be elided (inferred to balance). */
  amount: Amount | null,
  /**
   * Typed key-value metadata in display order. Each entry's
   * [`MetaEntryDto::mismatched`] is ignored: the backend derives it against
   * the key's registered type.
   */
  metadata: Array<MetaEntryDto>,
  /** Tags to attach to this posting; only each tag's ID is read. */
  tags: Array<TagInfo>,
  /** Accrual spread start date. `None` means no spreading. */
  spread_from: IsoDate | null,
  /** Accrual spread end date (inclusive — the last day of the spread). `None` means no spreading. */
  spread_until: IsoDate | null,
  /** Price annotation (`@` per unit, `@@` total), or `None`. */
  price: Quote | null,
  /** Cost basis (`{}` per unit, `{{}}` total), or `None`. */
  cost: Cost | null,
};

/** The body of `POST /auth/tokens`, which makes a machine token. */
export type NewToken = {
  /**
   * What to call it, which none of the user's live machine tokens may share.
   * Control and invisible characters are dropped, and so is all after 64
   * characters.
   */
  name: string,
  /** When it stops working. */
  expires_at: IsoTimestamp,
};

/**
 * The user-supplied fields for a new transaction.
 *
 * The backend assigns the `id` and appends the initial audit entry.
 */
export type NewTransaction = {
  /** Transaction date. */
  date: IsoDate,
  /** Free-text description (raw narration). Empty string if not provided. */
  description: string,
  /**
   * Typed key-value metadata in display order. Each entry's
   * [`MetaEntryDto::mismatched`] is ignored: the backend derives it against
   * the key's registered type.
   */
  metadata: Array<MetaEntryDto>,
  /** Reconciliation status. */
  reconciliation: Reconciliation,
  /** Tags to attach to this transaction; only each tag's ID is read. */
  tags: Array<TagInfo>,
  /** All postings. */
  postings: Array<NewPosting>,
};

/**
 * Arguments of a command that takes none.
 *
 * Serialises to `{}` and reads any JSON value, which it ignores.
 */
export type NoArgs = Record<string, never>;

/** Arguments for the `patch_commodity` command. */
export type PatchCommodityArgs = {
  /** Commodity ID. */
  id: string,
  /** The changes to apply. */
  patch: CommodityPatch,
};

/**
 * A recurring budget period.
 *
 * Deserialisation validates through the constructors, so a decoded value
 * never carries an out-of-range month or day, or a zero-length `Custom`.
 */
export type Period =
  | { "type": "daily" }
  | { "type": "weekly" }
  | { "type": "fortnightly",
    /** Any date within the cycle; defines the phase. */
    anchor: string,
  }
  | { "type": "monthly" }
  | { "type": "quarterly" }
  | { "type": "financial_year",
    /** 1-based month (1–12). */
    start_month: number,
    /**
     * 1-based day of month (1–28).
     *
     * Capped at 28 to remain valid for every month (including February in
     * non-leap years), avoiding cross-field validation of `(month, day)`.
     */
    start_day: number,
  }
  | { "type": "financial_quarter",
    /** 1-based month (1–12). See [`BuildError::InvalidMonth`]. */
    start_month: number,
    /**
     * 1-based day of month (1–28). See [`BuildError::InvalidDay`].
     *
     * Capped at 28 to remain valid for every month (including February
     * in non-leap years), avoiding cross-field validation of
     * `(month, day)`.
     */
    start_day: number,
  }
  | { "type": "calendar_year" }
  | { "type": "custom",
    /** Days component. */
    days: number | null,
    /** Weeks component. */
    weeks: number | null,
    /** Months component. */
    months: number | null,
  };

/** Metadata for a single installed plugin, returned by the `list_plugins` command. */
export type PluginInfo = {
  /** Human-readable plugin name as reported by the WASM component. */
  name: string,
  /** What the plugin does. */
  kind: PluginKind,
  /** Integer ABI version the plugin was compiled against. */
  sdk_abi: number,
  /**
   * Basename of the `.wasm` source file (filename only, no directory component).
   *
   * Extracted on the native side before crossing the API boundary so that
   * WASM-side path manipulation is not needed (WASM `Path` only understands
   * `/` as a separator and would misparse Windows-style backslash paths).
   */
  file_name: string,
  /** Path of the `.wasm` source file on the machine that loaded it. */
  source_path: string,
  /**
   * Whether the plugin was compiled against a deprecated ABI version.
   *
   * `true` when the plugin's `sdk_abi` falls in the deprecated-but-still-loaded
   * range (between `HOST_ABI_DEPRECATED_MIN` and `HOST_ABI_MIN` in `bc-plugins`).
   * The plugin still loads but support will be dropped at the next breaking ABI bump.
   */
  is_deprecated: boolean,
};

/** What a plugin does. */
export type PluginKind = "importer" | "reporter";

/** One leg of a double-entry transaction. */
export type Posting = {
  /** Stable posting identifier (UUID string). */
  id: string,
  /** Account reference — carries the stable ID and human-readable display name. */
  account: AccountRef,
  /** Posting amount — stored, or derived when the source document elided it. */
  amount: PostingAmount,
  /** Typed key-value metadata in display order. Repeated keys are legal. */
  metadata: Array<MetaEntryDto>,
  /** Tags attached to this posting itself; transaction tags are not repeated here. */
  tags: Array<TagInfo>,
  /** Accrual spread start date. `None` means no spreading applied. */
  spread_from: IsoDate | null,
  /** Accrual spread end date (inclusive — the last day of the spread). `None` means no spreading applied. */
  spread_until: IsoDate | null,
  /** Price annotation (`@` per unit, `@@` total), or `None`. */
  price: Quote | null,
  /** Cost basis (`{}` per unit, `{{}}` total), or `None`. */
  cost: Cost | null,
};

/**
 * The amount a posting carries, stored or derived.
 *
 * A leg whose amount the source document elides has no stored amount; it
 * absorbs its transaction's residual instead, derived on read and never
 * persisted (`docs/DESIGN.md` §4.4). This type keeps the two cases distinct so
 * a derived value can never be mistaken for a stated one — in particular, no
 * variant here can be sent back through [`EditPosting`], whose `amount` stays
 * `Option<Amount>`.
 */
export type PostingAmount = { "Stored": Amount } | { "Derived": Array<Amount> } | "Ambiguous";

/**
 * Changes to one stored posting; an absent field is left unchanged.
 *
 * A field that can be cleared, a double option in Rust, is `null` on the wire
 * to clear it.
 */
export type PostingChanges = {
  /** New account, by ID or colon path. */
  account?: string,
  /** New amount. */
  amount?: Amount,
  /** New price; `null` clears it. */
  price?: Quote | null,
  /**
   * New cost basis, which keeps the stored lot date and label; `null`
   * clears the cost with both.
   */
  cost?: Quote | null,
  /** New lot date. The posting must have a cost, stored or given here. */
  lot_date?: IsoDate,
  /** New lot label. The posting must have a cost, stored or given here. */
  lot_label?: string,
  /** New accrual spread; `null` clears it. */
  spread?: Spread | null,
  /** Metadata to write, as for [`TransactionChanges::set_metadata`]. */
  set_metadata?: Array<TypedMeta>,
  /** Metadata keys to remove, with every entry under each. */
  clear_metadata?: Array<string>,
  /** Tags to add, each by ID or path. A path naming no tag creates it. */
  add_tags?: Array<string>,
  /** Tags to remove, each by ID or path. A path naming no tag is ignored. */
  remove_tags?: Array<string>,
};

/** A posting to write. */
export type PostingDraft = {
  /** The account, by ID or colon path such as `Assets:Bank`. */
  account: string,
  /** The amount, or `None` to elide it. */
  amount: Amount | null,
  /** Price annotation, or `None`. */
  price: Quote | null,
  /** Cost basis, or `None`. */
  cost: Cost | null,
  /** Accrual spread, or `None`. */
  spread: Spread | null,
  /** Metadata in display order. A key may repeat. */
  metadata: Array<TypedMeta>,
  /** Tags, each by ID or path. A path naming no tag creates it. */
  tags: Array<string>,
};

/** Names one posting of the transaction as stored. */
export type PostingSelector =
  | { "kind": "named",
    /** A posting ID, or an account by ID or colon path. */
    name: string,
  }
  | { "kind": "account_amount",
    /** The account, by ID or colon path. */
    account: string,
    /** The posting's stated amount. */
    amount: Amount,
  };

/** One change to a transaction's postings. */
export type PostingStep =
  | { "kind": "add",
    /** The posting to add. */
    posting: PostingDraft,
  }
  | { "kind": "set",
    /** The posting to change. */
    posting: PostingSelector,
    /** What changes; the rest is kept. */
    changes: PostingChanges,
  }
  | { "kind": "remove",
    /** The posting to remove. */
    posting: PostingSelector,
  };

/** Arguments for the `preview_archive_account` command. */
export type PreviewArchiveAccountArgs = {
  /** Account ID. */
  id: string,
};

/** Arguments for the `preview_close_account` command. */
export type PreviewCloseAccountArgs = {
  /** Account ID. */
  id: string,
  /** The prospective closing date. */
  on: IsoDate,
};

/** Arguments for the `preview_import` command. */
export type PreviewImportArgs = {
  /** The profile's unique name. */
  profile: string,
};

/** One leg as the document states it. */
export type PreviewLeg = {
  /** The account path as stated. */
  account: string,
  /** The amount, or `None` for the elided residual. */
  amount: Amount | null,
  /** What a commit would do with the leg. */
  fate: LegFateInfo,
  /**
   * The `source_ref_…` id of the tombstone holding the leg's slot, when
   * the user deleted this leg from a transaction that still exists;
   * releasing it lets the next import reattach the leg.
   */
  tombstone: string | null,
};

/** What `preview_import` produced. */
export type PreviewResult =
  | { "kind": "ready" } & ImportPreview
  | { "kind": "failed" } & ImportFailure;

/** One parsed row and what a commit would do with it. */
export type PreviewRow = {
  /** Where the source says the row came from. */
  location: string,
  /** The row's date, `YYYY-MM-DD`. */
  date: string,
  /** The row's description. */
  description: string,
  /** What the commit would do with the row. */
  fate: RowFateInfo,
  /** The row's legs, in document order. */
  legs: Array<PreviewLeg>,
  /** Diagnostics at the row's location. */
  diagnostics: Array<DiagnosticInfo>,
  /** The balance-drift warning that names this row, as its message. */
  drift: string | null,
};

/** Arguments for the `preview_upload` command. */
export type PreviewUploadArgs = {
  /** The import profile's name. */
  profile: string,
  /** The statements, in the order an upload would store them. */
  files: Array<StatementFile>,
};

/** One import profile with its configuration. */
export type ProfileDetail = {
  /** The profile's ID. */
  id: string,
  /** The profile's unique name. */
  name: string,
  /** The importer the profile names, loaded or not. */
  importer: string,
  /**
   * The importer configuration.
   *
   * JavaScript rounds an integer past 2^53 when it parses this. The
   * `config_text` of `list_import_profiles` keeps every digit.
   */
  config: Record<string, unknown>,
  /** When the profile was created. */
  created_at: IsoTimestamp,
};

/** How one profile's run ended. */
export type ProfileOutcome =
  | { "status": "planned",
    /** What a commit would write. */
    preview: ImportPreview,
    /**
     * What stops the plan from being clean. Empty when a commit would
     * write every row the source holds.
     */
    blockers: Array<ImportBlocker>,
  }
  | { "status": "committed",
    /** What the run wrote. */
    result: ImportResult,
    /** Advisory warnings about the rows it wrote. */
    warnings: Array<Warning>,
  }
  | { "status": "failed",
    /** Why it stopped. */
    failure: ImportFailure,
  };

/** One profile's share of a [`SyncReport`]. */
export type ProfileRun = {
  /** The profile's name. */
  profile: string,
  /** The importer the profile names. */
  importer: string,
  /** How the run ended. */
  outcome: ProfileOutcome,
};

/** Every fact query text resolves against: the server's query catalog. */
export type QueryCatalog = {
  /** Every account, archived ones included. */
  accounts: Array<CatalogPath>,
  /** Every tag. */
  tags: Array<CatalogPath>,
  /** Every commodity, for currency markers. */
  commodities: Array<CatalogCommodity>,
  /** Every registered metadata key. */
  meta_keys: Array<CatalogKey>,
  /**
   * The ids of the archived accounts in `accounts`: they resolve, but the
   * palette does not offer them.
   */
  archived: Array<string>,
};

/**
 * One problem with query text: what is wrong, and the byte range
 * `[start, end)` of the text it concerns.
 *
 * The range indexes the `query` of the request that failed. The stats,
 * sparkline and budget pages send a reprint with some top-level conjuncts
 * stripped, so slice that text, never the stored filter.
 */
export type QueryProblem = {
  /** What is wrong. */
  message: string,
  /** Byte offset of the first character concerned. */
  start: number,
  /** Byte offset one past the last character concerned. */
  end: number,
};

/**
 * A figure stated against a posting's amount, per unit or in total.
 *
 * Mirrors `bc_models::Quote`: `@ 332 AUD` / `{105 AUD}` are per unit,
 * `@@ 6.37 AUD` / `{{210 AUD}}` are totals. Serialises as an externally
 * tagged enum (`{"per_unit": {...}}` / `{"total": {...}}`), matching the
 * model's `rename_all = "snake_case"`.
 */
export type Quote = { "per_unit": Amount } | { "total": Amount };

/** Reconciliation status of a transaction, matching `bc_models::Reconciliation` 1:1. */
export type Reconciliation = "Unreconciled" | "Flagged" | "Reconciled";

/** Arguments for the `record_depreciation` command. */
export type RecordDepreciationArgs = {
  /** The account to depreciate. */
  account: string,
  /** The expense account to debit. */
  expense_account: string,
  /** Last day of the depreciation period. */
  as_of: IsoDate,
};

/** Arguments for the `record_transaction` command. */
export type RecordTransactionArgs = {
  /** Transaction date. */
  date: IsoDate,
  /** Free-text description. */
  description: string,
  /** Metadata in display order. A key may repeat. */
  metadata: Array<TypedMeta>,
  /** Tags, each by ID or path. A path naming no tag creates it. */
  tags: Array<string>,
  /** The postings, in display order. */
  postings: Array<PostingDraft>,
};

/** Arguments for the `record_valuation` command. */
export type RecordValuationArgs = {
  /** The account to value. */
  account: string,
  /** The account taking the opposite posting of the valuation gap. */
  counterpart: string,
  /** The market value; must be positive. */
  value: Amount,
  /** Who or what the value comes from. */
  source: ValuationSource,
  /** Business date of the valuation. */
  date: IsoDate,
};

/** What `record_transaction` wrote. */
export type RecordedTransaction = {
  /** The transaction as stored. */
  transaction: Transaction,
  /** The tag paths the call created, sorted. */
  created_tags: Array<string>,
};

/** Position of the last row of a register page: the next page starts after it. */
export type RegisterCursor = {
  /** Date of the last row. */
  date: IsoDate,
  /** Transaction id of the last row. */
  id: string,
};

/** Arguments for the `register_metadata_key` command. */
export type RegisterMetadataKeyArgs = {
  /** The key to register. */
  key: string,
  /** The type to give it when it is not registered yet. */
  ty: MetaTypeDto,
};

/** A page of register rows. */
export type RegisterPage = {
  /** The rows, newest first. */
  rows: Array<RegisterRow>,
  /** Total matching rows across every page. */
  total: number,
  /** Cursor for the next page; `None` when this page reached the end. */
  next_cursor: RegisterCursor | null,
  /**
   * The accounts whose postings make up the rows' amounts: the one asked
   * for and, with sub-accounts, every one below it, archived included.
   */
  account_ids: Array<string>,
  /**
   * Whether an archived sub-account shapes any matching row, on this page or
   * another: it moved money in the row, or holds some of the balance after
   * it. `false` without sub-accounts.
   */
  includes_archived: boolean,
};

/** Arguments for the `register_page` command. */
export type RegisterPageArgs = {
  /** The page request. */
  request: RegisterRequest,
};

/** One page of the register for a sidebar account. */
export type RegisterRequest = {
  /**
   * The global filter; the UI has already resolved the display window into
   * its date bounds (none for all time).
   */
  filter: Filter,
  /** The account whose page is shown. */
  account_id: string,
  /** `true` folds the account's subtree into the scope. */
  include_descendants: boolean,
  /** Resume after this row; `None` for the first page. */
  cursor: RegisterCursor | null,
  /** Maximum rows to return. */
  limit: number,
};

/**
 * A register row: the matched transaction plus the scope's running balances
 * after it.
 */
export type RegisterRow = {
  /** The whole matched transaction (never pruned server-side). */
  transaction: Transaction,
  /** Posting ids of the legs that matched the posting-scoped predicates. */
  matched_postings: Array<string>,
  /**
   * The net of the scope's legs, one amount per commodity in the order each
   * first appears. Empty when no leg on the scope carries an amount.
   */
  headline: Array<Amount>,
  /**
   * The price of the only leg behind `headline`, if there is exactly one
   * and it carries a price.
   */
  headline_price: Quote | null,
  /**
   * Real scope balance after this transaction, in the row's focal
   * commodity; `None` when the transaction moved two or more commodities on
   * the scope.
   */
  balance_after: Amount | null,
  /**
   * Running sum of the matching rows' focal movements up to and including
   * this one, anchored at the oldest match; `None` under the same condition.
   */
  filtered_sum_after: Amount | null,
};

/** What the `register_metadata_key` command did. */
export type RegisteredKey = {
  /** The key, normalised to lowercase. */
  key: string,
  /** The type the key holds, its own when it was already registered. */
  ty: MetaTypeDto,
  /** Whether this call added the key. */
  created: boolean,
};

/** One rejected statement leg: a source reference with no live posting. */
export type RejectedLeg = {
  /** The `source_ref_…` ID to release. */
  reference: string,
  /**
   * Path of the account the statement row was on (e.g.
   * `Assets:Bank:Everyday`).
   */
  account: string,
  /** The statement row's date. */
  date: IsoDate,
  /** The statement row's narration. */
  narration: string,
  /** The statement row's amount; `None` for an elided leg. */
  amount: Amount | null,
};

/** A rejected statement row, as the user would release it. */
export type RejectedRow =
  | { "kind": "leg",
    /** The live transaction the leg was deleted from. */
    transaction_id: string,
    /** The deleted leg. */
    leg: RejectedLeg,
  }
  | { "kind": "transaction",
    /** The deleted transaction's ID. */
    deleted_transaction_id: string,
    /** Its rejected legs. */
    legs: Array<RejectedLeg>,
  };

/** Arguments for the `release_rejected_sources` command. */
export type ReleaseRejectedSourcesArgs = {
  /** `source_ref_…` or `transaction_…` IDs to release. */
  targets: Array<string>,
};

/** Arguments for the `remove_budget_revision` command. */
export type RemoveBudgetRevisionArgs = {
  /** Budget ID. */
  budget_id: string,
  /** Revision ID. */
  revision_id: string,
};

/** Arguments for the `remove_statement` command. */
export type RemoveStatementArgs = {
  /** The import profile's name. */
  profile: string,
  /** The file to delete, as `list_statements` names it. */
  file_name: string,
};

/** Arguments for the `rename_metadata_key` command. */
export type RenameMetadataKeyArgs = {
  /** The key's current name. */
  from: string,
  /** The name to give it. */
  to: string,
};

/** Arguments for the `rename_tag` command. */
export type RenameTagArgs = {
  /** Tag ID. */
  id: string,
  /** New leaf name. */
  new_name: string,
};

/** Arguments for the `reopen_account` command. */
export type ReopenAccountArgs = {
  /** Account ID. */
  id: string,
};

/** The success body of every command. */
export type Reply<T> = {
  /** The command's output; `null` for a command that returns nothing. */
  value: T,
  /**
   * What is worth saying about a call that succeeded anyway; empty in the
   * common case. Findings that are a report's content stay in `value`.
   */
  warnings: Array<Warning>,
};

/** Which edge a column's cells line up on. */
export type ReportAlign = "start" | "end";

/** One piece of a section. No block holds a block. */
export type ReportBlock =
  | { "stats": Array<ReportStat> }
  | { "table": ReportTable }
  | { "chart": ReportChart }
  | { "transactions": ReportTransactionGroups }
  | { "note": ReportNote };

/** One value the surface formats. */
export type ReportCell =
  | "empty"
  | { "text": string }
  | { "amount": Amount }
  | { "number": DecimalString }
  | { "percent": DecimalString }
  | { "date": IsoDate }
  | { "account": string }
  | { "tag": string };

/** A chart. */
export type ReportChart = {
  /** The heading of the chart. */
  title: string | null,
  /** How the series are plotted. */
  kind: ReportChartKind,
  /** The data. */
  series: Array<ReportSeries>,
  /** The currency code of every [`ReportPoint::y`], or `None` for bare numbers. */
  unit: string | null,
};

/** How a chart plots its series. */
export type ReportChartKind = "bar" | "stacked_bar" | "line" | "area" | "pie" | "split_bar";

/** One value a [`ReportParamKind::Choice`] offers. */
export type ReportChoice = {
  /** What the run receives. */
  value: string,
  /** What a person sees. */
  label: string,
};

/** A table column. */
export type ReportColumn = {
  /** The heading of the column. */
  label: string,
  /** Which edge the column's cells line up on. */
  align: ReportAlign,
};

/** One report definition with its configuration. */
export type ReportDefinitionDetail = {
  /** The definition's ID. */
  id: string,
  /** The definition's unique name. */
  name: string,
  /** The reporter the definition names, loaded or not. */
  reporter: string,
  /**
   * The reporter configuration.
   *
   * JavaScript rounds an integer past 2^53 when it parses this.
   */
  config: Record<string, unknown>,
  /** When the definition was created. */
  created_at: IsoTimestamp,
};

/** A saved report definition, as a list shows it. */
export type ReportDefinitionInfo = {
  /** The definition's ID. */
  id: string,
  /** The definition's unique name. */
  name: string,
  /** The reporter the definition names, loaded or not. */
  reporter: string,
  /** Whether the reporter is loaded. */
  installed: boolean,
  /** When the definition was created. */
  created_at: IsoTimestamp,
};

/** The document a report returns. Every text in it is plain, without markup. */
export type ReportDocument = {
  /** The heading of the report. */
  title: string,
  /** A line under the title. */
  subtitle: string | null,
  /** The body, in order. */
  sections: Array<ReportSection>,
  /** Problems with the data that the reader should know about. */
  warnings: Array<string>,
};

/** A set of transactions under one heading. */
export type ReportGroup = {
  /** What a [`ReportRow::target`] names. */
  key: string,
  /** The heading of the group. */
  label: string,
  /** The total shown for the group. */
  total: Amount | null,
  /** The transactions, in order. */
  items: Array<ReportItem>,
};

/** What a report is and the parameters a run takes. */
export type ReportInfo = {
  /** The name shown for the report. */
  title: string,
  /** One line saying what the report answers. */
  description: string,
  /** The parameters, in the order to ask for them. */
  params: Array<ReportParamSpec>,
};

/** One transaction of a group. */
export type ReportItem = {
  /** The transaction. */
  transaction: Transaction,
  /**
   * The IDs of the postings the report is about. Empty means the whole
   * transaction.
   */
  postings: Array<string>,
  /** The figure this report counts for the item. */
  amount: Amount | null,
  /** A remark shown with the item. */
  note: string | null,
};

/** Arguments for the commands that act on one report definition. */
export type ReportNameArgs = {
  /** The definition's name. */
  name: string,
};

/** Plain text, no markup. */
export type ReportNote = {
  /** The text. */
  text: string,
  /** How the note reads. */
  tone: ReportTone,
};

/** One parameter of a report run. */
export type ReportParam = {
  /** The parameter's key. */
  key: string,
  /** Its value. */
  value: ReportParamValue,
};

/** What a parameter accepts. */
export type ReportParamKind =
  | "text"
  | "date"
  | "range"
  | "account"
  | "tag"
  | "boolean"
  | { "choice": Array<ReportChoice> };

/** One parameter of a run. */
export type ReportParamSpec = {
  /** What the value is filed under. */
  key: string,
  /** What a person sees. */
  label: string,
  /** A run without a value is refused. */
  required: boolean,
  /** What the parameter accepts. */
  kind: ReportParamKind,
  /** The value of a parameter the caller omits. */
  default: ReportParamValue | null,
};

/** The value of a parameter, in the variant of its [`ReportParamKind`]. */
export type ReportParamValue =
  | { "text": string }
  | { "date": IsoDate }
  | { "range": {
      /** The first day. */
      from: IsoDate,
      /** The day after the last. */
      until: IsoDate,
      }
  }
  | { "account": string }
  | { "tag": string }
  | { "boolean": boolean }
  | { "choice": string };

/** One value of a series. */
export type ReportPoint = {
  /** Where the value sits: text or a date, except in a share chart. */
  x: ReportCell,
  /** The value. */
  y: DecimalString,
};

/** A table row. */
export type ReportRow = {
  /** One cell per column. */
  cells: Array<ReportCell>,
  /** How the row reads. */
  tone: ReportTone,
  /**
   * The [`ReportGroup::key`] of a transaction group in the same document, which
   * a surface can jump to.
   */
  target: string | null,
};

/** A titled run of blocks. */
export type ReportSection = {
  /** The heading of the section. */
  title: string | null,
  /** A surface that can fold sections starts this one folded. */
  collapsed: boolean,
  /** The contents, in order. */
  blocks: Array<ReportBlock>,
};

/** A named run of points. */
export type ReportSeries = {
  /** The name of the series. */
  label: string,
  /** The points, in order. */
  points: Array<ReportPoint>,
};

/** A headline figure. */
export type ReportStat = {
  /** What the figure is. */
  label: string,
  /** The figure. */
  value: ReportCell,
  /** How the figure reads. */
  tone: ReportTone,
};

/** Rows under headed columns. */
export type ReportTable = {
  /** The heading of the table. */
  title: string | null,
  /** The columns, in order. */
  columns: Array<ReportColumn>,
  /** The rows, in order. */
  rows: Array<ReportRow>,
  /** A closing row, such as totals. */
  footer: ReportRow | null,
};

/**
 * How a value reads. A surface shows it as colour and as a mark that does not
 * depend on colour.
 */
export type ReportTone = "neutral" | "good" | "warn" | "bad";

/** Sets of transactions. */
export type ReportTransactionGroups = {
  /** The heading of the block. */
  title: string | null,
  /** The groups, in order. */
  groups: Array<ReportGroup>,
};

/** Arguments for the `resolve_effective_date` command. */
export type ResolveEffectiveDateArgs = {
  /** Budget ID. */
  budget_id: string,
  /** Requested date. */
  date: IsoDate,
  /** Revision to ignore while resolving. */
  exclude_revision_id: string | null,
};

/** Arguments for the `restore_database` command. */
export type RestoreDatabaseArgs = {
  /** Path of the backup to restore. */
  path: string,
};

/**
 * What the `retype_metadata_key` command did.
 *
 * Both counts are zero when the key already held the type, since no entry is
 * rewritten.
 */
export type RetypeCounts = {
  /** The type the key held before. */
  from: MetaTypeDto,
  /** Entries that read as the new type. */
  refitted: number,
  /**
   * Entries kept as text and flagged, because they do not read as the new
   * type.
   */
  mismatched: number,
};

/** Arguments for the `retype_metadata_key` command. */
export type RetypeMetadataKeyArgs = {
  /** The key to retype. */
  key: string,
  /** The type to give it. */
  ty: MetaTypeDto,
};

/** Arguments for the `reverse_transaction` command. */
export type ReverseTransactionArgs = {
  /** Transaction ID. */
  id: string,
};

/** Arguments for the `revise_budget` command. */
export type ReviseBudgetArgs = {
  /** Budget ID. */
  budget_id: string,
  /** Revision to amend, or `None` to add one. */
  revision_id: string | null,
  /** Revision start. */
  effective_from: IsoDate,
  /** Display name. */
  name: string | null,
  /** Target expression. */
  target: string | null,
  /** Target currency. */
  target_currency: string | null,
  /** Spend or save intent. */
  intent: BudgetIntent | null,
  /** Rollover policy. */
  rollover: RolloverPolicy,
  /** Budget period. */
  period: Period,
  /** Tag filter, or `None` if unfiltered; only the ID is read. */
  tag_filter: TagInfo | null,
};

/** Rollover policy — what happens to unspent funds at period end. */
export type RolloverPolicy = "carry_forward" | "reset_to_zero" | "cap_at_target";

/** What a commit would do with one row. */
export type RowFateInfo =
  | { "kind": "create" }
  | { "kind": "attach",
    /** The existing transaction's id. */
    owner: string,
  }
  | { "kind": "already_imported",
    /** The existing transaction's id. */
    owner: string,
  }
  | { "kind": "conflict",
    /** Those transactions' ids. */
    owners: Array<string>,
  }
  | { "kind": "skipped",
    /** The skip cause's label. */
    cause: string,
  }
  | { "kind": "rejected",
    /**
     * The deleted transaction's id; releasing it lets the next import
     * recreate the row.
     */
    deleted: string,
  };

/** What a budget tree row stands for. */
export type RowKind = "budget" | "account" | "unallocated" | "unbudgeted";

/** Arguments for the `run_report` command. */
export type RunReportArgs = {
  /** The definition's name. */
  name: string,
  /**
   * Values for the parameters that `describe_report` lists. One left out
   * takes its default.
   */
  params?: Array<ReportParam>,
};

/** Arguments for the `search_transactions` command. */
export type SearchTransactionsArgs = {
  /** The query text and window to search. */
  filter: Filter,
};

/** Arguments for the `set_loan_terms` command. */
export type SetLoanTermsArgs = {
  /** The account holding the loan. */
  account: string,
  /** Original principal; its commodity is the loan's. */
  principal: Amount,
  /** Annual interest rate as a fraction, such as `0.065` for 6.5 %. */
  annual_rate: DecimalString,
  /** Date the loan started. */
  start_date: IsoDate,
  /** Total term in months. */
  term_months: number,
  /** How often repayments fall due. */
  repayment_frequency: Period,
  /** How interest compounds. */
  compounding_frequency: CompoundingFrequency,
  /** Accounts whose balances reduce the principal that accrues interest. */
  offset_accounts: Array<string>,
};

/** Arguments for the `set_reconciliation` command. */
export type SetReconciliationArgs = {
  /** Transaction ID. */
  id: string,
  /** The new state. */
  reconciliation: Reconciliation,
};

/**
 * API contract type for application settings.
 *
 * Produced by the `get_settings` command, for the settings page and for
 * clients that work out a period. This type lives in `bc-api`
 * (the WASM-safe API boundary crate) because `bc-config::Settings` cannot
 * be used directly on the WASM side — it carries native-only dependencies.
 */
export type SettingsInfo = {
  /** Financial year start month (1-based, 1–12). */
  financial_year_start_month: number,
  /** Financial year start day (1-based, 1–28). */
  financial_year_start_day: number,
  /** Fortnightly anchor date as `"YYYY-MM-DD"`, or `None` if not configured. */
  fortnightly_anchor: string | null,
  /** Display commodity code (e.g. `"AUD"`). */
  display_commodity: string,
  /** Resolved database file path as a UTF-8 string. */
  db_path: string,
  /** Ordered list of plugin search directory paths as UTF-8 strings. */
  plugin_paths: Array<string>,
  /**
   * First existing config file path on this platform, or the first candidate
   * path if no config file has been written yet.
   *
   * Used by the UI to show the user where to find or create the config file
   * without hardcoding platform-specific paths.
   */
  config_file_path: string | null,
};

/** One source an importer read, such as a statement file, and how it fared. */
export type SourceOutcomeInfo = {
  /** The source as the importer names it, e.g. `statements/2025-06.csv`. */
  source: string,
  /** Whether it parsed. */
  status: SourceStatusInfo,
};

/** Whether a [`SourceOutcomeInfo`]'s source parsed. */
export type SourceStatusInfo =
  | { "kind": "parsed",
    /** Directives the source yielded. */
    directives: number,
  }
  | { "kind": "failed",
    /** Why, as the importer put it. */
    reason: string,
  };

/**
 * A single data point in a cash-flow sparkline: a time-bucket label plus net
 * inflow and outflow.
 */
export type SparkPoint = {
  /** X-axis label, e.g. `"apr"`, `"w03"`, `"Q2"`. */
  label: string,
  /** Net inflow for the bucket (non-negative). */
  inflow: Amount,
  /** Net outflow for the bucket (non-negative magnitude, plotted separately). */
  outflow: Amount,
  /**
   * Whether an archived sub-account moved money in the bucket. `false`
   * without sub-accounts.
   */
  includes_archived: boolean,
};

/** The dates a posting accrues over, both included. */
export type Spread = {
  /** The first day. */
  from: IsoDate,
  /** The last day. */
  until: IsoDate,
};

/** A statement's name and content. */
export type StatementFile = {
  /** The name an upload would store it under. */
  file_name: string,
  /** Its bytes, as padded standard base64. */
  content: string,
};

/** A statement file that an import profile reads. */
export type StatementInfo = {
  /** Its name in the profile's directory. */
  file_name: string,
  /** Its size in bytes. */
  bytes: number,
};

/** A statement stored where its import profile reads. */
export type StoredUpload = {
  /** The name the statement is stored under. */
  file_name: string,
  /** Whether the same file was there before, so nothing was written. */
  already_present: boolean,
};

/** Arguments for the `sync_profiles` command. */
export type SyncProfilesArgs = {
  /**
   * The one profile to run, by name. `None` runs every profile in name
   * order.
   */
  profile?: string | null,
  /** Plan each profile and write nothing. */
  dry_run: boolean,
  /**
   * Add the metadata keys that rows already imported state and their
   * transactions lack. Nothing stored changes or goes.
   */
  fill_metadata: boolean,
};

/** What `sync_profiles` did. */
export type SyncReport = {
  /**
   * The pre-import snapshot's path, when the call took one. One snapshot
   * covers every profile.
   */
  snapshot: string | null,
  /** One entry per profile, in the order they ran. */
  profiles: Array<ProfileRun>,
};

/**
 * A tag on the wire: its stable ID and its colon-joined path.
 *
 * Reads fill `path` from the current hierarchy. Writes read `id` only and
 * never parse `path`, so a tag renamed while a client holds it still
 * resolves to the right tag.
 */
export type TagInfo = {
  /** Stable tag ID string. */
  id: string,
  /** Full colon-joined path (e.g. `person:alice`). */
  path: string,
};

/** A token, without its secret. */
export type TokenInfo = {
  /** The token's ID, which revokes it and is not a secret. */
  id: string,
  /** What the token is for. */
  kind: TokenKind,
  /** What its owner calls it. For a login token this is the computer's name. */
  name: string,
  /** When it was made. */
  created_at: IsoTimestamp,
  /** When it was last used, to within an hour; `null` when it never was. */
  last_used_at: IsoTimestamp | null,
  /** When it stops working. Each use of a login token moves this on. */
  expires_at: IsoTimestamp,
};

/** What a token is for. */
export type TokenKind = "login" | "machine";

/** A transaction as shown in the register. */
export type Transaction = {
  /** Stable identifier. */
  id: string,
  /** Transaction date. */
  date: IsoDate,
  /** Free-text description (raw imported narration). */
  description: string,
  /**
   * Typed key-value metadata in display order. Repeated keys are legal, and
   * `payee` holds no privileged position among them.
   */
  metadata: Array<MetaEntryDto>,
  /** Reconciliation status. */
  reconciliation: Reconciliation,
  /** Tags attached to this transaction. */
  tags: Array<TagInfo>,
  /** All postings. */
  postings: Array<Posting>,
  /** Audit trail entries (chronological). */
  audit: Array<AuditEntry>,
  /**
   * Whether the postings balance per commodity by weight, as
   * `bc_models::Transaction::balanced` decides. Drives the unbalanced pill.
   */
  balanced: boolean,
  /** ID of the transaction this one reverses, when it is a reversal. */
  reverses: string | null,
};

/** Changes to the transaction itself; an absent field is left unchanged. */
export type TransactionChanges = {
  /** New date. */
  date?: IsoDate,
  /** New description. */
  description?: string,
  /**
   * Metadata to write. The entries under a key replace every stored entry
   * under it, where the first one stood. A new key goes last.
   */
  set_metadata?: Array<TypedMeta>,
  /** Metadata keys to remove, with every entry under each. */
  clear_metadata?: Array<string>,
  /** Tags to add, each by ID or path. A path naming no tag creates it. */
  add_tags?: Array<string>,
  /** Tags to remove, each by ID or path. A path naming no tag is ignored. */
  remove_tags?: Array<string>,
};

/** How much import provenance a transaction carries. */
export type TransactionProvenance = {
  /** Imported legs attached to the transaction, one reference each. */
  rows: number,
  /**
   * Paths of the accounts those legs were imported into (e.g.
   * `Assets:Bank:Everyday`).
   */
  accounts: Array<string>,
};

/** Arguments for the `transaction_provenance` command. */
export type TransactionProvenanceArgs = {
  /** Transaction ID. */
  id: string,
};

/** Names one stored transaction. */
export type TransactionTarget =
  | { "kind": "id",
    /** The transaction ID. */
    id: string,
  }
  | { "kind": "find",
    /** The account, by ID or colon path. Its sub-accounts do not count. */
    account: string,
    /** The transaction's date. */
    date: IsoDate,
    /** The signed amount of that posting, in any commodity. */
    amount?: DecimalString,
  };

/** A proposed transfer pair surfaced to the UI for one-click confirmation. */
export type TransferSuggestion = {
  /** The outgoing (debit) leg's transaction ID. */
  debit: string,
  /** The incoming (credit) leg's transaction ID. */
  credit: string,
  /** The transfer magnitude. */
  amount: Amount,
  /** The debit leg's value date (ISO 8601). */
  date_debit: string,
  /** The credit leg's value date (ISO 8601). */
  date_credit: string,
  /** Display name of the debit leg's account. */
  debit_account: string,
  /** Display name of the credit leg's account. */
  credit_account: string,
  /** The debit leg's bank narration. */
  debit_narration: string,
  /** The credit leg's bank narration. */
  credit_narration: string,
};

/**
 * One metadata entry with its value as typed.
 *
 * The value takes the key's registered type. A key the registry does not hold
 * takes the type the text reads as.
 */
export type TypedMeta = {
  /** The key, in any case. */
  key: string,
  /** The value as typed. */
  value: string,
};

/** Arguments for the `unarchive_account` command. */
export type UnarchiveAccountArgs = {
  /** Account ID. */
  id: string,
};

/** Why a series went unchecked. */
export type UncheckedReasonInfo =
  | "missing_account"
  | "unknown_commodity"
  | "overflow"
  | "ledger_unreadable";

/** Arguments for the `unmerge_transaction` command. */
export type UnmergeTransactionArgs = {
  /** The merged transaction. */
  transaction: string,
};

/** An account path or commodity code naming nothing, and the legs it costs. */
export type UnresolvedItem = {
  /** The path or code as the plan renders it. */
  name: string,
  /** Legs skipped because of it. */
  postings: number,
};

/** Arguments for the `update_account` command. */
export type UpdateAccountArgs = {
  /** Account ID. */
  id: string,
  /** The account's event count when the editor loaded it. */
  expected_events: number,
  /** The changes to apply. */
  patch: AccountPatchDto,
};

/** Arguments for the `update_backup_settings` command. */
export type UpdateBackupSettingsArgs = {
  /** The settings to persist. */
  settings: BackupSettings,
};

/**
 * Arguments for the `update_import_profile` command.
 *
 * A field left out, or `null`, keeps its stored value.
 */
export type UpdateImportProfileArgs = {
  /** The profile's current name. */
  name: string,
  /** The name to give it. */
  new_name?: string | null,
  /** The importer to use instead. */
  importer?: string | null,
  /**
   * The configuration that replaces the whole stored one. It takes the
   * same values as in `create_import_profile`.
   */
  config?: Record<string, unknown> | null,
};

/**
 * Arguments for the `update_report_definition` command.
 *
 * A field left out, or `null`, keeps its stored value.
 */
export type UpdateReportDefinitionArgs = {
  /** The definition's current name. */
  name: string,
  /** The name to give it. */
  new_name?: string | null,
  /** The report plugin to use instead. */
  reporter?: string | null,
  /**
   * The configuration that replaces the whole stored one. It takes the
   * same values as in `create_report_definition`.
   */
  config?: Record<string, unknown> | null,
};

/** Whether an upload would take one statement. */
export type UploadCheck =
  | { "status": "accepted",
    /** Whether the same file is there already. */
    already_present: boolean,
  }
  | { "status": "refused",
    /** Why. */
    error: BcError,
  };

/** What uploading a set of statements would do, computed without storing one. */
export type UploadPreview = {
  /** What an upload would do with each statement, in the order sent. */
  files: Array<UploadCheck>,
  /**
   * A dry run of the profile over its stored statements and the accepted
   * ones. `None` when no statement was accepted.
   */
  run: ProfileRun | null,
};

/**
 * Who or what a recorded market value comes from, matching
 * `bc_models::ValuationSource` 1:1.
 */
export type ValuationSource =
  | "manual_estimate"
  | "professional_appraisal"
  | "tax_assessment"
  | "market_data"
  | "agreed_value";

/** A row's traffic light. Ordered so that `max` is the worst. */
export type Verdict = "good" | "warn" | "bad";

/** An advisory note about a call that succeeded anyway. */
export type Warning = {
  /** What the warning is about, for a client that branches on it. */
  kind: WarningKind,
  /**
   * The account the warning concerns, if it concerns one, so a client can
   * mark that leg.
   */
  account_id: string | null,
  /** The warning's display text. */
  message: string,
  /**
   * The amounts `message` states, for a client that formats money itself.
   * An [`WarningKind::Unbalanced`] warning has one per commodity left over;
   * it has none when a total exceeds the decimal range. Every other kind
   * has none.
   */
  amounts: Array<Amount>,
};

/**
 * What a [`Warning`] is about.
 *
 * All but the last eight mirror `bc_core::Warning`'s variants.
 */
export type WarningKind =
  | "commodity_outside_account_list"
  | "posting_before_account_opened"
  | "posting_after_account_closed"
  | "posting_into_archived_account"
  | "quote_in_own_commodity"
  | "unbalanced"
  | "unbalanced_merge"
  | "merge_moved_date"
  | "budget_sign_flip"
  | "inverted_spread"
  | "later_valuation_exists"
  | "other_commodity_held"
  | "depreciation_in_other_commodity"
  | "declaration_conflict"
  | "balance_drift"
  | "declaration_not_applied"
  | "tag_created"
  | "metadata_mismatch"
  | "imported_posting_removed"
  | "importer_not_installed"
  | "profile_config_invalid"
  | "reporter_not_installed"
  | "narrowed_archive"
  | "applied_transaction";

/**
 * The intersection of a revision's reign with a display window.
 *
 * `start`/`end` are the inclusive/exclusive bounds of the slice of the window
 * this revision governs. `covers_full_window` is `true` only when that slice is
 * the entire window (the revision alone governs it).
 */
export type WindowOverlap = {
  /** First day this revision is active within the window (inclusive). */
  start: IsoDate,
  /** Exclusive end of the active range within the window. */
  end: IsoDate,
  /** `true` when the active range spans the entire display window. */
  covers_full_window: boolean,
};

// MARK: Commands

/** Every command's argument and output type, by name. */
export interface Commands {
  /**
   * Changes some fields of one budget revision, and never adds a revision.
   *
   * It amends the revision governing `as_of`, or the first revision when
   * `as_of` precedes them all. `governing` in the reply is the amended
   * revision.
   */
  amend_budget: { args: AmendBudgetArgs; output: BudgetInfo };
  /**
   * Changes parts of a stored transaction, with accounts, tags, metadata and
   * postings named as typed.
   *
   * Whatever no change names is kept. Nothing is written, tags included,
   * when any check fails. The write is refused with a conflict when the
   * transaction changed since the command read it. Tags the command created
   * by then stay, and the error names them.
   */
  amend_transaction: { args: AmendTransactionArgs; output: AmendedTransaction };
  /**
   * Computes a loan's repayments from its latest terms and the current
   * balances of its offset accounts.
   */
  amortization_schedule: { args: AmortizationScheduleArgs; output: AmortizationSchedule };
  /**
   * Applies an edited working export as one import batch.
   *
   * A file with any problem is refused whole, listing every problem, one
   * per line. Otherwise each transaction that was changed, reconciled or
   * deleted since the export is refused and the rest are written, each
   * flagged for review if `flag` is set. The file is read on its own: an
   * `include` in it is a problem.
   */
  apply_transactions: { args: ApplyTransactionsArgs; output: ApplyReport };
  /** Archives an account, optionally with its active descendants. */
  archive_account: { args: ArchiveAccountArgs; output: null };
  /** Archives a budget. */
  archive_budget: { args: ArchiveBudgetArgs; output: null };
  /** Snapshots the database to the managed backup directory. */
  backup_database: { args: NoArgs; output: BackupInfo };
  /**
   * Reports an asset account's acquisition cost less its recorded
   * depreciation, or `None` without an acquisition cost.
   */
  book_value: { args: BookValueArgs; output: Amount | null };
  /**
   * Reports every active budget over its own period holding a date.
   *
   * Each budget's window is one period of its governing revision, counted
   * from that revision's `effective_from`: a monthly budget effective on
   * the 15th runs from the 15th to the 14th. `get_budget_overview` reports
   * one calendar window for all budgets, so the two can show different
   * figures for one budget on one day.
   */
  budget_status: { args: BudgetStatusArgs; output: Array<BudgetStatusRow> };
  /**
   * Totals postings by account over a window, rolled up the account tree.
   *
   * A posting counts on its transaction's date, and a spread does not move
   * it. Archived accounts are included. An unregistered commodity is
   * refused.
   */
  category_report: { args: CategoryReportArgs; output: CategoryReport };
  /** Closes an account on a date, optionally with its open descendants. */
  close_account: { args: CloseAccountArgs; output: null };
  /**
   * Runs an import profile, refusing a source that changed since
   * its preview.
   */
  commit_import: { args: CommitImportArgs; output: CommitResult };
  /** Creates an account. */
  create_account: { args: CreateAccountArgs; output: AccountDetail };
  /**
   * Creates an account from a colon path, with any missing ancestors.
   *
   * An account already at the path is reused when every attribute given
   * matches it, and refused when one differs. Ancestors get only a name and
   * a type.
   */
  create_account_path: { args: CreateAccountPathArgs; output: CreatedAccounts };
  /**
   * Creates a new budget on an account.
   *
   * `governing` in the reply is the budget's first revision, even when it
   * takes effect later.
   */
  create_budget: { args: CreateBudgetArgs; output: BudgetInfo };
  /** Creates a new commodity/currency. */
  create_currency: { args: CreateCurrencyArgs; output: CommodityInfo };
  /**
   * Creates an import profile.
   *
   * One whose importer is not loaded, or refuses the config, is saved with
   * a warning.
   */
  create_import_profile: { args: CreateImportProfileArgs; output: ProfileDetail };
  /**
   * Saves a report definition.
   *
   * One whose report plugin is not loaded is saved with a warning. A loaded
   * plugin checks the config, and nothing is saved when it refuses.
   */
  create_report_definition: { args: CreateReportDefinitionArgs; output: ReportDefinitionDetail };
  /** Creates the full colon-path tag hierarchy, returning the leaf ID. */
  create_tag: { args: CreateTagArgs; output: string };
  /** Creates a new transaction. */
  create_transaction: { args: CreateTransactionArgs; output: CreatedTransaction };
  /** Deletes one backup from the open ledger's pool. */
  delete_backup: { args: DeleteBackupArgs; output: null };
  /** Deletes a commodity/currency. */
  delete_currency: { args: DeleteCurrencyArgs; output: null };
  /**
   * Deletes an import profile.
   *
   * The batches it ran stay, without a profile name, and so do their
   * transactions.
   */
  delete_import_profile: { args: DeleteImportProfileArgs; output: null };
  /** Deletes a metadata key, returning the entries removed with it. */
  delete_metadata_key: { args: DeleteMetadataKeyArgs; output: MetadataUsage };
  /** Deletes a report definition. */
  delete_report_definition: { args: ReportNameArgs; output: null };
  /** Deletes a tag. */
  delete_tag: { args: DeleteTagArgs; output: null };
  /** Deletes a transaction, keeping or forgetting its import provenance. */
  delete_transaction: { args: DeleteTransactionArgs; output: DeleteOutcome };
  /**
   * Gets what a report is and the parameters a run takes.
   *
   * A definition whose plugin is not loaded is refused.
   */
  describe_report: { args: ReportNameArgs; output: ReportInfo };
  /**
   * Discards an import batch, snapshotting first when
   * `backup.auto-pre-discard` is on.
   */
  discard_batch: { args: BatchArgs; output: DiscardInfo };
  /** Applies a desired transaction state (edit in place). */
  edit_transaction: { args: EditTransactionArgs; output: null };
  /**
   * Renders transactions through an exporter plugin and returns the files.
   *
   * Nothing is written on the server.
   */
  export_ledger: { args: ExportLedgerArgs; output: ExportedLedger };
  /**
   * Finds the commodity a code, symbol or alias names.
   *
   * A code matches in any case, a symbol or an alias exactly.
   */
  find_commodity: { args: FindCommodityArgs; output: CommodityInfo };
  /** Gets one account, named by ID or colon path, with its editable fields. */
  get_account_detail: { args: GetAccountDetailArgs; output: AccountDetail };
  /** Gets period-bucketed cash-flow data for a sparkline chart. */
  get_account_sparkline: { args: GetAccountSparklineArgs; output: Array<SparkPoint> };
  /**
   * Gets inflow, outflow, internal and balance stats for an account over
   * the `date_from`–`date_until` window.
   */
  get_account_stats: { args: GetAccountStatsArgs; output: AccountStats };
  /** Reads the current backup settings. */
  get_backup_settings: { args: NoArgs; output: BackupSettings };
  /**
   * Gets budget tree and summary for a display window.
   *
   * The window is the calendar period of `period_type` holding
   * `period_start`, the same for every budget. A budget whose own periods
   * do not line up with it has its target pro-rated over the overlap.
   * `budget_status` reports each budget over its own period, so the two
   * can show different figures for one budget on one day.
   */
  get_budget_overview: { args: GetBudgetOverviewArgs; output: BudgetOverview };
  /** Gets the transactions behind one budget tree row. */
  get_budget_row_transactions: { args: GetBudgetRowTransactionsArgs; output: Array<BudgetRowTransaction> };
  /** Gets one import profile with its config. */
  get_import_profile: { args: GetImportProfileArgs; output: ProfileDetail };
  /** Gets native period breakdown for one budget in a display window. */
  get_native_periods: { args: GetNativePeriodsArgs; output: Array<NativePeriodRow> };
  /** Gets one report definition with its config. */
  get_report_definition: { args: ReportNameArgs; output: ReportDefinitionDetail };
  /**
   * Gets the settings the ledger was opened with.
   *
   * An edit to the config file shows here once the server restarts.
   */
  get_settings: { args: NoArgs; output: SettingsInfo };
  /** Loads one transaction by ID. */
  get_transaction: { args: GetTransactionArgs; output: Transaction };
  /** Loads the audit trail for a transaction. */
  get_transaction_audit: { args: GetTransactionAuditArgs; output: Array<AuditEntry> };
  /**
   * Lists every account, archived included, with its editable fields,
   * in tree order.
   */
  list_account_details: { args: NoArgs; output: Array<AccountDetail> };
  /** Lists all active accounts. */
  list_accounts: { args: NoArgs; output: Array<AccountNode> };
  /** Lists existing backups. */
  list_backups: { args: NoArgs; output: Array<BackupInfo> };
  /** Lists a budget's revisions for a display window. */
  list_budget_revisions: { args: ListBudgetRevisionsArgs; output: Array<BudgetRevisionView> };
  /** Lists the active budgets, each with the revision governing a date. */
  list_budgets: { args: ListBudgetsArgs; output: Array<BudgetInfo> };
  /** Lists registered commodities/currencies. */
  list_currencies: { args: NoArgs; output: Array<CommodityInfo> };
  /** Lists every import batch, newest first. */
  list_import_batches: { args: NoArgs; output: Array<ImportBatchInfo> };
  /** Lists every import profile and whether its importer is loaded. */
  list_import_profiles: { args: NoArgs; output: ImportProfiles };
  /** Lists every registered metadata key with its type. */
  list_metadata_keys: { args: NoArgs; output: Array<MetaKeyDefDto> };
  /** Lists installed plugins. */
  list_plugins: { args: NoArgs; output: Array<PluginInfo> };
  /** Lists rejected statement rows. */
  list_rejected_sources: { args: ListRejectedSourcesArgs; output: Array<RejectedRow> };
  /**
   * Lists every report definition by name, and whether its report plugin is
   * loaded.
   */
  list_report_definitions: { args: NoArgs; output: Array<ReportDefinitionInfo> };
  /** Lists the statement files an import profile reads, by name. */
  list_statements: { args: ListStatementsArgs; output: Array<StatementInfo> };
  /** Lists all tags as id/path pairs. */
  list_tags: { args: NoArgs; output: Array<TagInfo> };
  /** Merges two single-posting transactions into one. */
  merge_transactions: { args: MergeTransactionsArgs; output: null };
  /** Counts the entries stored under every registered metadata key. */
  metadata_usage: { args: NoArgs; output: Array<MetadataKeyUsage> };
  /** Lists a text metadata key's stored values containing a needle. */
  metadata_values: { args: MetadataValuesArgs; output: Array<MetaValueCount> };
  /**
   * Reports net worth over the asset and liability accounts.
   *
   * Archived accounts are included, and one is listed only while it holds
   * something. An unregistered commodity is refused.
   */
  net_worth: { args: NetWorthArgs; output: NetWorth };
  /** Changes the given fields of a commodity and leaves the rest. */
  patch_commodity: { args: PatchCommodityArgs; output: CommodityInfo };
  /** Previews what archiving an account would do. */
  preview_archive_account: { args: PreviewArchiveAccountArgs; output: ArchivePreviewDto };
  /** Previews what closing an account on a date would do. */
  preview_close_account: { args: PreviewCloseAccountArgs; output: ClosePreviewDto };
  /**
   * Computes what discarding an import batch would do, writing
   * nothing.
   */
  preview_discard: { args: BatchArgs; output: DiscardPreview };
  /** Dry-runs an import profile and reports each row's fate. */
  preview_import: { args: PreviewImportArgs; output: PreviewResult };
  /**
   * Checks statements as an upload would, then dry-runs the profile as if
   * the accepted ones were stored. Stores nothing.
   */
  preview_upload: { args: PreviewUploadArgs; output: UploadPreview };
  /** Fetches every fact query text resolves against. */
  query_catalog: { args: NoArgs; output: QueryCatalog };
  /**
   * Records an asset account's depreciation since the last one recorded, or
   * since it was acquired.
   */
  record_depreciation: { args: RecordDepreciationArgs; output: null };
  /**
   * Records a transaction whose accounts, tags and metadata are named as
   * typed. It is stored reconciled, since a person entered it.
   *
   * Nothing is written, tags included, when any check fails.
   */
  record_transaction: { args: RecordTransactionArgs; output: RecordedTransaction };
  /**
   * Records an asset account's market value on a date, returning the
   * valuation's ID.
   *
   * The gap between `value` and the account's balance on `date` is posted
   * against `counterpart`.
   */
  record_valuation: { args: RecordValuationArgs; output: string };
  /** Registers a metadata key with a type; an existing key keeps its own. */
  register_metadata_key: { args: RegisterMetadataKeyArgs; output: RegisteredKey };
  /** Fetches one page of the account register with running balances. */
  register_page: { args: RegisterPageArgs; output: RegisterPage };
  /** Releases rejected statement rows so a re-import can offer them again. */
  release_rejected_sources: { args: ReleaseRejectedSourcesArgs; output: number };
  /** Removes a budget revision. */
  remove_budget_revision: { args: RemoveBudgetRevisionArgs; output: null };
  /**
   * Deletes a statement file that an import profile reads.
   *
   * A file is refused while the ledger holds postings that no other
   * statement of the profile accounts for.
   */
  remove_statement: { args: RemoveStatementArgs; output: null };
  /** Renames a metadata key, returning how many entries moved with it. */
  rename_metadata_key: { args: RenameMetadataKeyArgs; output: number };
  /** Renames a tag, keeping its subtree. */
  rename_tag: { args: RenameTagArgs; output: null };
  /** Reopens a closed account. */
  reopen_account: { args: ReopenAccountArgs; output: null };
  /** Resolves a snap effective date to the next grid boundary. */
  resolve_effective_date: { args: ResolveEffectiveDateArgs; output: EffectiveDate };
  /** Restores the database from a backup file (restarts the server). */
  restore_database: { args: RestoreDatabaseArgs; output: null };
  /**
   * Changes a metadata key's registered type, re-asserting every stored
   * value against it.
   */
  retype_metadata_key: { args: RetypeMetadataKeyArgs; output: RetypeCounts };
  /** Reverses a transaction, creating a linked negated reversal transaction. */
  reverse_transaction: { args: ReverseTransactionArgs; output: string };
  /** Adds or amends a budget revision. */
  revise_budget: { args: ReviseBudgetArgs; output: BudgetInfo };
  /**
   * Runs a report and returns its document. Nothing is stored.
   *
   * A definition whose plugin is not loaded is refused, and so is a
   * parameter that `describe_report` does not accept.
   */
  run_report: { args: RunReportArgs; output: ReportDocument };
  /** Runs a structured transaction search. */
  search_transactions: { args: SearchTransactionsArgs; output: Array<FilteredTransaction> };
  /** Sets the loan terms of an asset account, replacing any earlier ones. */
  set_loan_terms: { args: SetLoanTermsArgs; output: null };
  /** Sets a transaction's reconciliation state. */
  set_reconciliation: { args: SetReconciliationArgs; output: null };
  /** Proposes candidate transfer pairs for review. */
  suggest_transfers: { args: NoArgs; output: Array<TransferSuggestion> };
  /**
   * Runs one import profile, or every one in name order.
   *
   * A profile that fails does not stop the ones after it. The first
   * write waits for one snapshot, when `backup.auto-pre-import` is on.
   * A dry run writes nothing and takes no snapshot.
   */
  sync_profiles: { args: SyncProfilesArgs; output: SyncReport };
  /** Summarises the import provenance a transaction carries. */
  transaction_provenance: { args: TransactionProvenanceArgs; output: TransactionProvenance };
  /** Unarchives an archived account. */
  unarchive_account: { args: UnarchiveAccountArgs; output: null };
  /** Reverses the most recent merge on a transaction. */
  unmerge_transaction: { args: UnmergeTransactionArgs; output: string };
  /** Applies a patch to an account whose event count is unchanged. */
  update_account: { args: UpdateAccountArgs; output: AccountDetail };
  /** Persists updated backup settings. */
  update_backup_settings: { args: UpdateBackupSettingsArgs; output: null };
  /**
   * Changes the given fields of an import profile and leaves the rest.
   *
   * The importer checks the config on every save, a rename included, and a
   * refusal is a warning.
   */
  update_import_profile: { args: UpdateImportProfileArgs; output: ProfileDetail };
  /**
   * Changes the given fields of a report definition and leaves the rest.
   *
   * A new plugin or config is checked as in `create_report_definition`. A
   * rename checks neither.
   */
  update_report_definition: { args: UpdateReportDefinitionArgs; output: ReportDefinitionDetail };
}

// MARK: Limits

/** Most an uploaded statement, or any other request body, may hold, in MiB. */
export const MAX_BODY_MIB = 64;

// MARK: Errors

/** What each kind's `detail` holds, and its message with `{}` for that text. */
const ERRORS: Record<
  BcError['kind'],
  { detail: 'none' | 'text' | 'problems'; message: string }
> = {
  not_found: { detail: 'text', message: "not found: {}" },
  validation: { detail: 'text', message: "validation error: {}" },
  conflict: { detail: 'text', message: "conflict: {}" },
  already_archived: { detail: 'text', message: "account already archived: {}" },
  already_closed: { detail: 'text', message: "account already closed: {}" },
  not_archived: { detail: 'text', message: "account is not archived: {}" },
  not_closed: { detail: 'text', message: "account is not closed: {}" },
  preflight: { detail: 'text', message: "{}" },
  contract_mismatch: { detail: 'text', message: "API contract mismatch: {}" },
  internal: { detail: 'text', message: "internal error: {}" },
  query: { detail: 'problems', message: "invalid query: {}" },
  signed_out: { detail: 'none', message: "your sign-in has expired. Open this site in a new tab to sign in, then try again." },
};

/** What stands between two problems in a message. */
const PROBLEM_SEPARATOR = "; ";

// MARK: Client

/**
 * Brands text as a decimal, or returns `null` when it is not a plain one such
 * as `-1234.50`. Surrounding space is dropped and the digits stay as typed.
 */
export function decimalString(text: string): DecimalString | null {
  const trimmed = text.trim();
  return /^-?\d+(\.\d+)?$/.test(trimmed) ? (trimmed as DecimalString) : null;
}

/** The name of a command. */
export type CommandName = keyof Commands;

/** What `call` takes after the name: nothing is needed when `{}` would do. */
export type CallArgs<N extends CommandName> = {} extends Commands[N]['args']
  ? [args?: Commands[N]['args']]
  : [args: Commands[N]['args']];

/** A failed call. Branch on `error.kind`; `message` is the text to show. */
export class ApiError extends Error {
  readonly error: BcError;
  /**
   * Whether the command may have run to its end, because no answer from it
   * arrived. A write that must not happen twice is not safe to repeat then.
   */
  readonly mayHaveRun: boolean;
  /** The HTTP status of the answer, or `undefined` when none arrived. */
  readonly status: number | undefined;

  constructor(
    error: BcError,
    options: ErrorOptions & { mayHaveRun?: boolean; status?: number } = {},
  ) {
    super(describe(error), options);
    this.name = 'ApiError';
    this.error = error;
    this.mayHaveRun = options.mayHaveRun ?? false;
    this.status = options.status;
  }
}

const signedOutListeners = new Set<() => void>();
const answeredListeners = new Set<() => void>();

/**
 * Runs `listener` on every 401, before the call that met it throws. Returns a
 * function that stops it.
 */
export function onSignedOut(listener: () => void): () => void {
  signedOutListeners.add(listener);
  return () => {
    signedOutListeners.delete(listener);
  };
}

/**
 * Runs `listener` on every request that succeeds. Returns a function that stops
 * it.
 */
export function onAnswered(listener: () => void): () => void {
  answeredListeners.add(listener);
  return () => {
    answeredListeners.delete(listener);
  };
}

/**
 * Runs a command and resolves to its reply, warnings included.
 *
 * Every failure throws an `ApiError`. A 401 comes from the server's sign-in or
 * from a proxy's, so it is `signed_out` whatever its body. A failed request, or
 * a body the server did not write, is `internal`.
 */
export async function call<N extends CommandName>(
  name: N,
  ...[args]: CallArgs<N>
): Promise<Reply<Commands[N]['output']>> {
  return send(`/rpc/${name}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(args ?? {}),
  });
}

/**
 * Stores a statement under its own name where an import profile reads, and
 * fails as `call` does. A repeat is safe: the same file again succeeds with
 * `already_present`, and a different one is a `conflict`.
 */
export async function upload(profile: string, file: File): Promise<Reply<StoredUpload>> {
  const path = [profile, file.name].map(encodeURIComponent).join('/');
  return send(`/uploads/${path}`, { method: 'PUT', body: file });
}

/** Sends a request that the server answers with a reply envelope. */
function send<T>(path: string, init: RequestInit): Promise<Reply<T>> {
  return request(path, init, (body): body is Reply<T> => isReply(body));
}

/**
 * Sends a request and resolves to the decoded body of a success, which is
 * `undefined` for a 204. `isExpected` says whether the body is one the route
 * answers with. Fails as `call` does.
 */
export async function request<T>(
  path: string,
  init: RequestInit,
  isExpected: (body: unknown) => body is T,
): Promise<T> {
  let status: number;
  let text: string;
  try {
    const response = await fetch(path, init);
    status = response.status;
    text = await response.text();
  } catch (cause) {
    throw internal(`network error: ${String(cause)}`, { cause, mayHaveRun: true });
  }

  if (status === 401) {
    for (const listener of signedOutListeners) listener();
    throw new ApiError({ kind: 'signed_out' }, { status });
  }
  const ok = status >= 200 && status < 300;
  // A proxy that gave up waiting answers 502 or 504. A 4xx turned the request away.
  const mayHaveRun = status < 400 || status >= 500;
  let decoded: unknown;
  if (status !== 204) {
    try {
      decoded = JSON.parse(text);
    } catch (cause) {
      const detail = ok ? `HTTP ${status}: undecodable response` : `HTTP ${status}: ${text}`;
      throw internal(detail, { cause, mayHaveRun, status });
    }
  }
  if (ok) {
    if (isExpected(decoded)) {
      for (const listener of answeredListeners) listener();
      return decoded;
    }
    throw internal(`HTTP ${status}: undecodable response`, { mayHaveRun, status });
  }
  if (isBcError(decoded)) throw new ApiError(decoded, { status });
  throw internal(`HTTP ${status}: ${text}`, { mayHaveRun, status });
}

function internal(
  detail: string,
  options: ErrorOptions & { mayHaveRun: boolean; status?: number },
): ApiError {
  return new ApiError({ kind: 'internal', detail }, options);
}

/** The text the Rust error displays. */
function describe(error: BcError): string {
  const { message } = ERRORS[error.kind];
  switch (error.kind) {
    case 'signed_out':
      return message;
    case 'query':
      return fill(message, error.detail.map((problem) => problem.message).join(PROBLEM_SEPARATOR));
    default:
      return fill(message, error.detail);
  }
}

function fill(message: string, text: string): string {
  // A function, because `replace` reads `$&` and the like in a string.
  return message.replace('{}', () => text);
}

function isReply(body: unknown): body is Reply<unknown> {
  return (
    typeof body === 'object' &&
    body !== null &&
    'value' in body &&
    'warnings' in body &&
    Array.isArray(body.warnings)
  );
}

function isBcError(body: unknown): body is BcError {
  if (typeof body !== 'object' || body === null || !('kind' in body)) return false;
  const { kind } = body;
  if (typeof kind !== 'string' || !Object.hasOwn(ERRORS, kind)) return false;
  const detail = 'detail' in body ? body.detail : undefined;
  switch (ERRORS[kind as BcError['kind']].detail) {
    case 'text':
      return typeof detail === 'string';
    case 'problems':
      return Array.isArray(detail) && detail.every((p) => typeof p?.message === 'string');
    case 'none':
      return true;
  }
}
