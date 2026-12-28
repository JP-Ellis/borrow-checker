//! Tracing/logging configuration for the BorrowChecker CLI.

use core::fmt;
use core::time::Duration;
use std::sync::LazyLock;
use std::time::Instant;

use owo_colors::OwoColorize as _;
use tracing::Event;
use tracing::Subscriber;
use tracing::debug;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::FmtContext;
use tracing_subscriber::fmt::FormatEvent;
use tracing_subscriber::fmt::FormatFields;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt as _;

/// Instant captured at process start, used to compute elapsed time for log lines.
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// A [`Duration`] wrapper that formats itself as `X.XXµs`, `X.XXms`, `X.XXs`, or `X.XXm`,
/// automatically choosing the largest unit that keeps the integer part non-zero.
struct Elapsed(Duration);

impl fmt::Display for Elapsed {
    #[inline]
    #[expect(
        clippy::cast_precision_loss,
        clippy::as_conversions,
        clippy::float_arithmetic,
        reason = "We accept losing precision when converting u128 micros to f64 \
        for human-friendly formatting, as we will be rounding to 2 decimal places anyway."
    )]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let micros = self.0.as_micros() as f64;
        if micros < 1_000.0 {
            write!(f, "{micros:.2}µs")
        } else if micros < 1_000_000.0 {
            write!(f, "{:.2}ms", micros / 1_000.0)
        } else if micros < 60_000_000.0 {
            write!(f, "{:.2}s", micros / 1_000_000.0)
        } else {
            write!(f, "{:.2}m", micros / 60_000_000.0)
        }
    }
}

/// Custom log event formatter with optional elapsed timestamp and span breadcrumbs.
struct LogFormat {
    /// Whether to prefix each line with the elapsed time since process start.
    display_timestamp: bool,
    /// Whether to prefix each line with the active span breadcrumb trail.
    show_spans: bool,
}

impl<S, N> FormatEvent<S, N> for LogFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    #[inline]
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let meta = event.metadata();
        let ansi = writer.has_ansi_escapes();

        if self.display_timestamp {
            let elapsed = Elapsed(START.elapsed());
            if ansi {
                write!(writer, "{} ", elapsed.dimmed())?;
            } else {
                write!(writer, "{elapsed} ")?;
            }
        }

        let level = *meta.level();
        if ansi {
            match level {
                tracing::Level::ERROR => write!(writer, "{} ", level.red())?,
                tracing::Level::WARN => write!(writer, "{} ", level.yellow())?,
                tracing::Level::INFO => write!(writer, "{} ", level.green())?,
                tracing::Level::DEBUG => write!(writer, "{} ", level.blue())?,
                tracing::Level::TRACE => write!(writer, "{} ", level.magenta())?,
            }
        } else {
            write!(writer, "{level} ")?;
        }

        if self.show_spans {
            let span = event
                .parent()
                .and_then(|id| ctx.span(id))
                .or_else(|| ctx.lookup_current());
            let scope = span.into_iter().flat_map(|s| s.scope().from_root());
            let mut seen = false;
            for s in scope {
                seen = true;
                if ansi {
                    write!(writer, "{}:", s.metadata().name().bold())?;
                } else {
                    write!(writer, "{}:", s.metadata().name())?;
                }
            }
            if seen {
                writer.write_char(' ')?;
            }
        }

        ctx.field_format().format_fields(writer.by_ref(), event)?;
        writeln!(writer)
    }
}

/// Initialise the tracing subscriber for the CLI.
///
/// Log level priority (highest to lowest):
/// 1. `RUST_LOG` environment variable.
/// 2. `-v`/`-q` flag counts, when either is non-zero.
/// 3. `config_log` — a `RUST_LOG`-style string from `[cli].log` in the
///    config file (e.g. `"bc_cli=debug,bc_core=info"`).
/// 4. Default `warn`.
///
/// | `-v`/`-q` flags   | Level  |
/// |-------------------|--------|
/// | `-q` (or more)    | error  |
/// | _(default)_       | warn   |
/// | `-v`              | info   |
/// | `-vv`             | debug (+ timestamps and span breadcrumbs) |
/// | `-vvv`            | trace (+ timestamps and span breadcrumbs) |
///
/// If `OTEL_EXPORTER_OTLP_ENDPOINT` is set, OpenTelemetry tracing is
/// initialised automatically via [`bc_otel::init`].
///
/// # Arguments
///
/// * `verbose` - Count of `-v` flags passed by the user.
/// * `quiet` - Count of `-q` flags passed by the user.
/// * `config_log` - Optional `RUST_LOG`-format filter from the config file.
///
/// # Returns
///
/// An [`bc_otel::OtelGuard`] that **must** be kept alive for the duration
/// of the process, or [`None`] if `OTEL_EXPORTER_OTLP_ENDPOINT` was not
/// set.
#[must_use = "dropping the returned `OtelGuard` shuts down telemetry; bind to a variable"]
pub(crate) fn setup_tracing(
    verbose: u8,
    quiet: u8,
    config_log: Option<&str>,
) -> Option<bc_otel::OtelGuard> {
    let (filter, show_spans) = if let Ok(rust_log) = std::env::var("RUST_LOG") {
        (EnvFilter::new(rust_log), false)
    } else if let Some((level, show_spans)) = flag_level(verbose, quiet) {
        (EnvFilter::new(level), show_spans)
    } else if let Some(log_filter) = config_log {
        (EnvFilter::new(log_filter), false)
    } else {
        (EnvFilter::new("warn"), false)
    };

    let ansi = std::io::IsTerminal::is_terminal(&std::io::stderr());

    let otel_guard = init_otel();

    tracing_subscriber::registry()
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .event_format(LogFormat {
                    display_timestamp: show_spans,
                    show_spans,
                })
                .with_ansi(ansi)
                .with_writer(std::io::stderr),
        )
        .with(otel_guard.as_ref().map(|_| bc_otel::tracing_layer()))
        .init();

    debug!("Tracing initialized");
    otel_guard
}

/// Initialises the tracing subscriber for `serve`.
///
/// `RUST_LOG` sets the level, else `-v` and `-q` as in [`setup_tracing`], else
/// it is `info`. `[cli].log` does not apply. Every line has a timestamp, and
/// colour only on a terminal without `NO_COLOR`. OTLP export works as in
/// [`setup_tracing`].
///
/// # Arguments
///
/// * `verbose` - Count of `-v` flags passed by the user.
/// * `quiet` - Count of `-q` flags passed by the user.
///
/// # Returns
///
/// The guard to keep alive while serving, or [`None`] without OTLP export.
#[must_use = "dropping the returned `OtelGuard` shuts down telemetry; bind to a variable"]
pub(crate) fn setup_serve_tracing(verbose: u8, quiet: u8) -> Option<bc_otel::OtelGuard> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new(flag_level(verbose, quiet).map_or("info", |(level, _)| level))
    });
    let mut lines = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
    // The layer already honours `NO_COLOR`, which `with_ansi(true)` overrides.
    if !std::io::IsTerminal::is_terminal(&std::io::stderr()) {
        lines = lines.with_ansi(false);
    }
    let otel_guard = init_otel();
    tracing_subscriber::registry()
        .with(filter)
        .with(lines)
        .with(otel_guard.as_ref().map(|_| bc_otel::tracing_layer()))
        .init();
    otel_guard
}

/// The level that `-v` and `-q` ask for, and whether it shows spans. `None`
/// without either flag.
fn flag_level(verbose: u8, quiet: u8) -> Option<(&'static str, bool)> {
    if verbose == 0 && quiet == 0 {
        return None;
    }
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "verbose and quiet are u8 values (max 255 each), so the \
        computed range [-254, 256] cannot overflow i32"
    )]
    let net = (1_i32 + i32::from(verbose) - i32::from(quiet)).clamp(0_i32, 4_i32);
    Some(match net {
        0_i32 => ("error", false),
        1_i32 => ("warn", false),
        2_i32 => ("info", false),
        3_i32 => ("debug", true),
        _ => ("trace", true),
    })
}

/// Starts OTLP export if `OTEL_EXPORTER_OTLP_ENDPOINT` is set.
#[expect(
    clippy::expect_used,
    reason = "OpenTelemetry initialisation failure is unrecoverable in a CLI binary; \
    the user must fix the OTLP endpoint configuration before the process can continue"
)]
fn init_otel() -> Option<bc_otel::OtelGuard> {
    std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT")
        .ok()
        .map(|_| bc_otel::init().expect("failed to initialise OpenTelemetry"))
}
