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

/// Wasmtime-generated bindings for the `report` WIT world.
#[expect(
    clippy::inline_modules,
    reason = "the module scopes the bindgen output under one name"
)]
pub(crate) mod bindings {
    wasmtime::component::bindgen!({
        path: "../bc-sdk/wit",
        world: "report",
        imports: { "borrow-checker:sdk/ledger.settings": trappable },
        with: {
            "borrow-checker:sdk/types": crate::host::bindings::borrow_checker::sdk::types,
            "borrow-checker:sdk/logger": crate::host::bindings::borrow_checker::sdk::logger,
        },
        additional_derives: [PartialEq],
    });
}

/// How long one call into a plugin may take, host functions included.
const TIME_LIMIT: Duration = Duration::from_secs(10);

/// How many bytes the memories and tables of one call may hold.
const MEMORY_LIMIT: usize = 256 << 20;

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
    /// The ledger, or the error a plugin gets for reading it where it may not.
    fn ledger(&self) -> Result<&dyn ReportLedger, ReportLedgerError> {
        self.ledger.as_deref().ok_or_else(|| {
            ReportLedgerError::Other("the ledger cannot be read from this call".to_owned())
        })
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
        emit_log(&self.plugin_name, level, &message, &fields);
    }
}

impl ledger::Host for ReportHostCtx {
    fn transactions(
        &mut self,
        query: String,
    ) -> Result<Vec<ledger::Transaction>, ledger::LedgerError> {
        self.ledger()
            .and_then(|ledger| ledger.transactions(&query))
            .and_then(|found| {
                found
                    .iter()
                    .map(report_translate::transaction_to_wit)
                    .collect()
            })
            .map_err(report_translate::ledger_error_to_wit)
    }

    fn accounts(&mut self) -> Result<Vec<ledger::Account>, ledger::LedgerError> {
        self.ledger()
            .and_then(ReportLedger::accounts)
            .and_then(|accounts| {
                accounts
                    .into_iter()
                    .map(report_translate::account_to_wit)
                    .collect()
            })
            .map_err(report_translate::ledger_error_to_wit)
    }

    fn balances(
        &mut self,
        account: String,
        dates: Vec<ledger::Date>,
        subtree: bool,
    ) -> Result<Vec<ledger::DatedBalance>, ledger::LedgerError> {
        let read = || {
            let days = dates
                .into_iter()
                .map(report_translate::date_from_wit)
                .collect::<Result<Vec<_>, _>>()
                .map_err(ReportLedgerError::Other)?;
            self.ledger()?.balances(&account, &days, subtree)
        };
        read()
            .map(|balances| {
                balances
                    .iter()
                    .map(report_translate::dated_balance_to_wit)
                    .collect()
            })
            .map_err(report_translate::ledger_error_to_wit)
    }

    fn tags(&mut self) -> Result<Vec<String>, ledger::LedgerError> {
        self.ledger()
            .and_then(ReportLedger::tags)
            .map_err(report_translate::ledger_error_to_wit)
    }

    /// Traps without a ledger, because the WIT function has no error.
    fn settings(&mut self) -> wasmtime::Result<ledger::LedgerSettings> {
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
        let left = TIME_LIMIT.saturating_sub(self.started.elapsed());
        let nanos = u64::try_from(left.as_nanos())?;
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
        let ctx = ReportHostCtx {
            table: ResourceTable::new(),
            wasi: WasiCtxBuilder::new().build(),
            plugin_name: plugin_name.to_owned(),
            ledger,
            memory: MemoryBudget::default(),
            started,
        };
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
