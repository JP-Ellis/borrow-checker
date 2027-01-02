//! What a report plugin sees of the host: the `report` WIT world, a WASI
//! context with no files, network or environment, and the limits on a call.

use core::time::Duration;
use std::sync::Arc;
use std::sync::mpsc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Instant;

use bc_core::ReportLedger;
use bc_core::ReportLedgerError;
use wasmtime::Engine;
use wasmtime::ResourceLimiter;
use wasmtime::Store;
use wasmtime::UpdateDeadline;
use wasmtime::component::HasSelf;
use wasmtime::component::Linker;
use wasmtime::component::Resource;
use wasmtime_wasi::ResourceTable;
use wasmtime_wasi::WasiCtx;
use wasmtime_wasi::WasiCtxBuilder;
use wasmtime_wasi::WasiCtxView;
use wasmtime_wasi::WasiView;
use wasmtime_wasi::clocks::WasiClocksView as _;
use wasmtime_wasi::p2::DynPollable;
use wasmtime_wasi::p2::bindings::clocks::monotonic_clock::Host as _;
use wasmtime_wasi::p2::bindings::sync::io::poll;

use self::bindings::borrow_checker::sdk::ledger;
use crate::host::bindings::borrow_checker::sdk::logger;
use crate::host::emit_log;
use crate::report_translate;
use crate::report_translate::cut_text;

/// Wasmtime-generated bindings for the `report` WIT world.
#[expect(
    clippy::inline_modules,
    reason = "the module scopes the bindgen output under one name"
)]
pub(crate) mod bindings {
    wasmtime::component::bindgen!({
        path: "../bc-sdk/wit",
        world: "report",
        imports: { "borrow-checker:sdk/ledger": trappable },
        with: {
            "borrow-checker:sdk/types": crate::host::bindings::borrow_checker::sdk::types,
            "borrow-checker:sdk/logger": crate::host::bindings::borrow_checker::sdk::logger,
        },
        additional_derives: [PartialEq],
    });
}

/// How long one call into a plugin may take, host functions included. A
/// ledger read that has started runs to its end.
const TIME_LIMIT: Duration = Duration::from_secs(10);

/// How many bytes the memories and tables of one call may hold.
const MEMORY_LIMIT: usize = 256 << 20;

/// How many dates one `balances` call may ask for.
const MAX_BALANCE_DATES: usize = 4096;

/// How many bytes the account path of one `balances` call may hold.
const MAX_ACCOUNT_BYTES: usize = 4 << 10;

/// How many bytes the query of one `transactions` call may hold.
const MAX_QUERY_BYTES: usize = 64 << 10;

/// How many fields of one log entry are kept.
const MAX_LOG_FIELDS: usize = 64;

/// How many pollables one `poll` call may wait on.
const MAX_POLLABLES: usize = 4096;

/// How often a running guest is made to check its clock.
const TICK: Duration = Duration::from_millis(100);

/// The limit that ended a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum LimitExceeded {
    /// The call ran for [`TIME_LIMIT`].
    #[error("exceeded its time limit")]
    Time,
    /// The guest asked for more than [`MEMORY_LIMIT`].
    #[error("exceeded its memory limit")]
    Memory,
}

// MARK: Context

/// The store data of one call into a report plugin.
pub(crate) struct ReportHostCtx {
    /// The resource table used by WASI.
    table: ResourceTable,
    /// The WASI context state.
    wasi: WasiCtx,
    /// The name attached to the plugin's log entries.
    plugin_name: String,
    /// The ledger the call may read, if any.
    ledger: Option<Arc<dyn ReportLedger>>,
    /// The memory the call has taken.
    memory: MemoryBudget,
    /// When the call started.
    started: Instant,
}

impl ReportHostCtx {
    /// Creates the data of a call that started at `started`.
    fn new(plugin_name: &str, ledger: Option<Arc<dyn ReportLedger>>, started: Instant) -> Self {
        Self {
            table: ResourceTable::new(),
            wasi: WasiCtxBuilder::new().build(),
            plugin_name: plugin_name.to_owned(),
            ledger,
            memory: MemoryBudget::default(),
            started,
        }
    }

    /// The ledger, or the error a plugin gets for reading it where it may not.
    fn ledger(&self) -> Result<&dyn ReportLedger, ReportLedgerError> {
        self.ledger.as_deref().ok_or_else(|| {
            ReportLedgerError::Other("the ledger cannot be read from this call".to_owned())
        })
    }

    /// How long the call may still run.
    fn time_left(&self) -> Duration {
        TIME_LIMIT.saturating_sub(self.started.elapsed())
    }

    /// Fails a call that has no time left.
    ///
    /// The epoch cannot stop a read once it runs, so each read checks first.
    fn check_time(&self) -> wasmtime::Result<()> {
        if self.time_left().is_zero() {
            return Err(LimitExceeded::Time.into());
        }
        Ok(())
    }

    /// Answers a guest's read of the ledger. The outer error ends the call.
    fn read<T>(
        &self,
        read: impl FnOnce(&dyn ReportLedger) -> Result<T, ReportLedgerError>,
    ) -> wasmtime::Result<Result<T, ledger::LedgerError>> {
        self.check_time()?;
        Ok(self
            .ledger()
            .and_then(read)
            .map_err(report_translate::ledger_error_to_wit))
    }
}

impl WasiView for ReportHostCtx {
    #[inline]
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl logger::Host for ReportHostCtx {
    #[inline]
    fn log(&mut self, level: logger::LogLevel, message: String, fields: Vec<logger::LogField>) {
        let kept: Vec<_> = fields
            .into_iter()
            .take(MAX_LOG_FIELDS)
            .map(|field| logger::LogField {
                key: cut_text(&field.key).into_owned(),
                value: cut_text(&field.value).into_owned(),
            })
            .collect();
        emit_log(&self.plugin_name, level, &cut_text(&message), &kept);
    }
}

impl ledger::Host for ReportHostCtx {
    fn transactions(
        &mut self,
        query: String,
    ) -> wasmtime::Result<Result<Vec<ledger::Transaction>, ledger::LedgerError>> {
        if query.len() > MAX_QUERY_BYTES {
            return Ok(Err(ledger::LedgerError::Other(format!(
                "a query takes at most {MAX_QUERY_BYTES} bytes, not {}",
                query.len()
            ))));
        }
        self.read(|ledger| {
            ledger
                .transactions(&query)?
                .iter()
                .map(report_translate::transaction_to_wit)
                .collect()
        })
    }

    fn accounts(&mut self) -> wasmtime::Result<Result<Vec<ledger::Account>, ledger::LedgerError>> {
        self.read(|ledger| {
            ledger
                .accounts()?
                .into_iter()
                .map(report_translate::account_to_wit)
                .collect()
        })
    }

    fn balances(
        &mut self,
        account: String,
        dates: Vec<ledger::Date>,
        subtree: bool,
    ) -> wasmtime::Result<Result<Vec<ledger::DatedBalance>, ledger::LedgerError>> {
        if account.len() > MAX_ACCOUNT_BYTES {
            return Ok(Err(ledger::LedgerError::Other(format!(
                "an account path takes at most {MAX_ACCOUNT_BYTES} bytes, not {}",
                account.len()
            ))));
        }
        if dates.len() > MAX_BALANCE_DATES {
            return Ok(Err(ledger::LedgerError::Other(format!(
                "a balance read takes at most {MAX_BALANCE_DATES} dates, not {}",
                dates.len()
            ))));
        }
        self.read(|ledger| {
            let days = dates
                .into_iter()
                .map(report_translate::date_from_wit)
                .collect::<Result<Vec<_>, _>>()
                .map_err(ReportLedgerError::Other)?;
            Ok(ledger
                .balances(&account, &days, subtree)?
                .iter()
                .map(report_translate::dated_balance_to_wit)
                .collect())
        })
    }

    fn tags(&mut self) -> wasmtime::Result<Result<Vec<String>, ledger::LedgerError>> {
        self.read(ReportLedger::tags)
    }

    /// Traps without a ledger, because the WIT function has no error.
    fn settings(&mut self) -> wasmtime::Result<ledger::LedgerSettings> {
        self.check_time()?;
        Ok(report_translate::settings_to_wit(
            &self.ledger()?.settings(),
        ))
    }
}

// MARK: Limits

/// Counts the memory of a store against [`MEMORY_LIMIT`].
#[derive(Default)]
struct MemoryBudget {
    /// The bytes granted so far. WASM memories and tables never shrink.
    held: usize,
}

impl MemoryBudget {
    /// Grants a growth from `current` to `desired` bytes.
    ///
    /// A refusal is an error and ends the call. Returning `false` would let
    /// the guest carry on, and a Rust guest then aborts with a trap that does
    /// not say why.
    fn grow(&mut self, current: usize, desired: usize) -> wasmtime::Result<bool> {
        let held = self.held.saturating_add(desired.saturating_sub(current));
        if held > MEMORY_LIMIT {
            return Err(LimitExceeded::Memory.into());
        }
        self.held = held;
        Ok(true)
    }
}

impl ResourceLimiter for MemoryBudget {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.grow(current, desired)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let bytes = |elements: usize| elements.saturating_mul(size_of::<usize>());
        self.grow(bytes(current), bytes(desired))
    }
}

// A sleeping guest runs no code, so the epoch cannot stop it. These waits end
// when the call has no time left.
impl poll::Host for ReportHostCtx {
    fn poll(&mut self, mut in_: Vec<Resource<DynPollable>>) -> wasmtime::Result<Vec<u32>> {
        if in_.len() > MAX_POLLABLES {
            wasmtime::bail!(
                "a poll takes at most {MAX_POLLABLES} pollables, not {}",
                in_.len()
            );
        }
        let nanos = u64::try_from(self.time_left().as_nanos())?;
        let timeout = self.clocks().subscribe_duration(nanos)?;
        let timeout_index = u32::try_from(in_.len())?;
        in_.push(Resource::new_borrow(timeout.rep()));

        let mut ready = poll::Host::poll(&mut self.table, in_)?;
        poll::HostPollable::drop(&mut self.table, timeout)?;
        ready.retain(|index| *index != timeout_index);
        if ready.is_empty() {
            return Err(LimitExceeded::Time.into());
        }
        Ok(ready)
    }
}

impl poll::HostPollable for ReportHostCtx {
    fn ready(&mut self, self_: Resource<DynPollable>) -> wasmtime::Result<bool> {
        poll::HostPollable::ready(&mut self.table, self_)
    }

    fn block(&mut self, self_: Resource<DynPollable>) -> wasmtime::Result<()> {
        poll::Host::poll(self, vec![self_]).map(drop)
    }

    fn drop(&mut self, rep: Resource<DynPollable>) -> wasmtime::Result<()> {
        poll::HostPollable::drop(&mut self.table, rep)
    }
}

// MARK: Calls

/// Creates the engine report plugins run on, whose guests can be interrupted.
///
/// # Errors
///
/// Returns a wasmtime error if the engine cannot be created.
pub(crate) fn engine() -> wasmtime::Result<Engine> {
    let mut config = wasmtime::Config::default();
    config.epoch_interruption(true);
    Engine::new(&config)
}

/// Creates a [`Linker`] with WASI, the logger and the ledger.
///
/// # Errors
///
/// Returns a wasmtime error if an import cannot be added.
pub(crate) fn linker(engine: &Engine) -> wasmtime::Result<Linker<ReportHostCtx>> {
    let mut linker = Linker::new(engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    linker.allow_shadowing(true);
    poll::add_to_linker::<ReportHostCtx, HasSelf<ReportHostCtx>>(&mut linker, |ctx| ctx)?;
    linker.allow_shadowing(false);
    logger::add_to_linker::<ReportHostCtx, HasSelf<ReportHostCtx>>(&mut linker, |ctx| ctx)?;
    ledger::add_to_linker::<ReportHostCtx, HasSelf<ReportHostCtx>>(&mut linker, |ctx| ctx)?;
    Ok(linker)
}

/// Runs `call` with a fresh store that holds it to the limits.
///
/// The call runs on a thread of its own, outside any async runtime: WASI and
/// the ledger both block on one, which panics from within a runtime. This
/// thread meanwhile advances the engine's epoch. An epoch only makes a guest
/// compare its own start with the clock, so the calls that share an engine do
/// not shorten one another.
///
/// # Arguments
///
/// * `engine` - The engine, from [`engine`].
/// * `plugin_name` - Name attached to the plugin's log entries.
/// * `ledger` - The ledger the plugin may read, or `None` when it may not.
/// * `call` - Instantiates the plugin in the store and calls it.
///
/// # Errors
///
/// Returns what `call` returns. A call stopped by a limit fails with an error
/// that downcasts to [`LimitExceeded`].
///
/// # Panics
///
/// Propagates a panic raised by `call`.
pub(crate) fn with_limits<T, F>(
    engine: &Engine,
    plugin_name: &str,
    ledger: Option<Arc<dyn ReportLedger>>,
    call: F,
) -> wasmtime::Result<T>
where
    F: FnOnce(&mut Store<ReportHostCtx>) -> wasmtime::Result<T> + Send,
    T: Send,
{
    let guest = move || {
        let started = Instant::now();
        let ctx = ReportHostCtx::new(plugin_name, ledger, started);
        let mut store = Store::new(engine, ctx);
        store.limiter(|data| &mut data.memory);
        store.set_epoch_deadline(1);
        store.epoch_deadline_callback(move |_| {
            if started.elapsed() < TIME_LIMIT {
                Ok(UpdateDeadline::Continue(1))
            } else {
                Err(LimitExceeded::Time.into())
            }
        });
        call(&mut store)
    };

    std::thread::scope(|scope| {
        let (running, finished) = mpsc::channel::<()>();
        let thread = scope.spawn(move || {
            let _running = running;
            guest()
        });
        // The sender is dropped when the call returns or panics.
        while finished.recv_timeout(TICK) == Err(RecvTimeoutError::Timeout) {
            engine.increment_epoch();
        }
        match thread.join() {
            Ok(outcome) => outcome,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::sync::Mutex;

    use bc_core::report_plugin::DatedBalance;
    use bc_core::report_plugin::LedgerAccount;
    use bc_core::report_plugin::LedgerSettings;
    use bc_core::report_plugin::LedgerTransaction;
    use bc_models::CommodityCode;
    use jiff::civil::Date;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use wasmtime::component::Component;

    use super::ledger::Host as _;
    use super::*;
    use crate::plugin_reporter;

    /// An empty ledger that logs the functions it is asked.
    #[derive(Default)]
    struct LoggingLedger(Mutex<Vec<&'static str>>);

    impl LoggingLedger {
        fn record(&self, call: &'static str) {
            self.0.lock().expect("no call panicked").push(call);
        }

        fn calls(&self) -> Vec<&'static str> {
            self.0.lock().expect("no call panicked").clone()
        }
    }

    impl ReportLedger for LoggingLedger {
        fn transactions(&self, _: &str) -> Result<Vec<LedgerTransaction>, ReportLedgerError> {
            self.record("transactions");
            Ok(vec![])
        }

        fn accounts(&self) -> Result<Vec<LedgerAccount>, ReportLedgerError> {
            self.record("accounts");
            Ok(vec![])
        }

        fn balances(
            &self,
            _: &str,
            _: &[Date],
            _: bool,
        ) -> Result<Vec<DatedBalance>, ReportLedgerError> {
            self.record("balances");
            Ok(vec![])
        }

        fn tags(&self) -> Result<Vec<String>, ReportLedgerError> {
            self.record("tags");
            Ok(vec![])
        }

        fn settings(&self) -> LedgerSettings {
            self.record("settings");
            LedgerSettings::builder()
                .today(date(2026, 8, 15))
                .display_commodity(CommodityCode::new("AUD"))
                .financial_year_start_month(7)
                .financial_year_start_day(1)
                .build()
        }
    }

    fn call_started_at(started: Instant) -> (Arc<LoggingLedger>, ReportHostCtx) {
        let ledger = Arc::new(LoggingLedger::default());
        let shared = Arc::<LoggingLedger>::clone(&ledger);
        (ledger, ReportHostCtx::new("test", Some(shared), started))
    }

    #[rstest]
    #[case::at_both_limits(4096, 4096, Ok(vec![]), &["balances"])]
    #[case::long_account(
        4097,
        1,
        Err("an account path takes at most 4096 bytes, not 4097"),
        &[]
    )]
    #[case::many_dates(
        1,
        4097,
        Err("a balance read takes at most 4096 dates, not 4097"),
        &[]
    )]
    fn balances_bounds_its_account_and_dates(
        #[case] length: usize,
        #[case] count: usize,
        #[case] expected: Result<Vec<ledger::DatedBalance>, &str>,
        #[case] calls: &[&str],
    ) {
        let (ledger, mut ctx) = call_started_at(Instant::now());
        let day = ledger::Date {
            year: 2026_i32,
            month: 8,
            day: 1,
        };
        let answer = ctx
            .balances("a".repeat(length), vec![day; count], false)
            .expect("the call has time left");
        assert_eq!(
            answer,
            expected.map_err(|message| ledger::LedgerError::Other(message.to_owned()))
        );
        assert_eq!(ledger.calls(), calls);
    }

    #[rstest]
    #[case::at_the_limit(64 << 10_i32, Ok(vec![]), &["transactions"])]
    #[case::over_the_limit(
        (64 << 10_i32) + 1,
        Err("a query takes at most 65536 bytes, not 65537"),
        &[]
    )]
    fn transactions_bounds_its_query(
        #[case] length: usize,
        #[case] expected: Result<Vec<ledger::Transaction>, &str>,
        #[case] calls: &[&str],
    ) {
        let (ledger, mut ctx) = call_started_at(Instant::now());
        let answer = ctx
            .transactions("q".repeat(length))
            .expect("the call has time left");
        assert_eq!(
            answer,
            expected.map_err(|message| ledger::LedgerError::Other(message.to_owned()))
        );
        assert_eq!(ledger.calls(), calls);
    }

    #[test]
    fn a_log_entry_is_cut() {
        let (_ledger, mut ctx) = call_started_at(Instant::now());
        let field = logger::LogField {
            key: "k".repeat(5000),
            value: "v".repeat(5000),
        };
        let log = tempfile::NamedTempFile::new().expect("a temporary file");
        let writer = log.reopen().expect("the file opens twice");
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Arc::new(writer))
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            logger::Host::log(
                &mut ctx,
                logger::LogLevel::Info,
                "m".repeat(5000),
                vec![field; 65],
            );
        });

        let text = std::fs::read_to_string(log.path()).expect("the log is text");
        assert!(text.contains(&format!("{}…", "m".repeat(4096))));
        assert!(!text.contains(&"m".repeat(4097)));
        let entry = format!("{}… = {}…", "k".repeat(4096), "v".repeat(4096));
        assert_eq!(text.matches(&entry).count(), 64);
    }

    #[test]
    fn a_poll_of_too_many_pollables_is_refused() {
        let (_ledger, mut ctx) = call_started_at(Instant::now());
        let pollables = core::iter::repeat_with(|| Resource::new_borrow(0))
            .take(4097)
            .collect();
        let error = poll::Host::poll(&mut ctx, pollables).expect_err("the poll is refused");
        assert_eq!(
            error.to_string(),
            "a poll takes at most 4096 pollables, not 4097"
        );
    }

    #[rstest]
    #[case::transactions(|ctx: &mut ReportHostCtx| ctx.transactions("q".to_owned()).map(drop))]
    #[case::accounts(|ctx: &mut ReportHostCtx| ctx.accounts().map(drop))]
    #[case::balances(|ctx: &mut ReportHostCtx| ctx.balances("a".to_owned(), vec![], false).map(drop))]
    #[case::tags(|ctx: &mut ReportHostCtx| ctx.tags().map(drop))]
    #[case::settings(|ctx: &mut ReportHostCtx| ctx.settings().map(drop))]
    fn an_expired_call_starts_no_read(
        #[case] read: fn(&mut ReportHostCtx) -> wasmtime::Result<()>,
    ) {
        let started = Instant::now()
            .checked_sub(TIME_LIMIT)
            .expect("the clock has run for longer than one call");
        let (ledger, mut ctx) = call_started_at(started);
        let error = read(&mut ctx).expect_err("the call has no time left");
        assert_eq!(error.downcast_ref(), Some(&LimitExceeded::Time));
        assert_eq!(ledger.calls(), Vec::<&str>::new());
    }

    /// A report plugin that loops as soon as it is instantiated.
    const ENDLESS_START: &str = r#"
        (component
          (core module $m
            (func $spin (loop (br 0)))
            (func (export "f"))
            (start $spin))
          (core instance $i (instantiate $m))
          (func $f (canon lift (core func $i "f")))
          (instance $reporter
            (export "sdk-abi" (func $f))
            (export "name" (func $f))
            (export "validate" (func $f))
            (export "describe" (func $f))
            (export "run" (func $f)))
          (export "borrow-checker:sdk/reporter@0.1.0" (instance $reporter)))
    "#;

    #[test]
    fn a_probe_that_never_returns_hits_the_time_limit() {
        let engine = engine().expect("the engine is created");
        let binary = wat::parse_str(ENDLESS_START).expect("the text parses");
        let component = Component::new(&engine, binary).expect("the component compiles");
        let linker = linker(&engine).expect("the linker is created");
        let error = plugin_reporter::probe(&component, &linker).expect_err("the probe is stopped");
        assert_eq!(error.downcast_ref(), Some(&LimitExceeded::Time));
    }
}
