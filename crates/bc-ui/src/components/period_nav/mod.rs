//! Shared period navigation: the display window and the period stepper component.
#![cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::mod_module_files,
        reason = "mod.rs collocates the component source with its SCSS module file"
    )
)]

use bc_api::Period;
#[cfg(target_arch = "wasm32")]
use bc_wasm::period::step_window;
use bc_wasm::period::window_containing;
use bc_wasm::period::window_label;
use jiff::Span;
use jiff::civil::Date;
#[cfg(target_arch = "wasm32")]
use leptos::prelude::*;
#[cfg(target_arch = "wasm32")]
use stylance::import_style;

use crate::period_defaults::PeriodDefaults;
#[cfg(target_arch = "wasm32")]
use crate::period_defaults::use_period_defaults;
#[cfg(target_arch = "wasm32")]
use crate::url_state::History;

#[cfg(target_arch = "wasm32")]
import_style!(style, "period_nav.module.scss");

/// Returns `true` when `date` falls outside the window that starts at
/// `window_start` for the given `period`.
///
/// A date is inside the window when its enclosing window start (per
/// [`window_containing`]) equals `window_start`; otherwise it is outside.
///
/// # Arguments
///
/// * `period` - The period granularity defining window boundaries.
/// * `window_start` - The first day of the currently-displayed window.
/// * `date` - The date to test.
///
/// # Returns
///
/// `true` if `date` is not within the window beginning at `window_start`.
#[must_use = "returns whether `date` lies outside the window"]
#[inline]
pub fn is_outside_window(
    period: &Period,
    window_start: jiff::civil::Date,
    date: jiff::civil::Date,
) -> bool {
    window_containing(period, date) != window_start
}

// MARK: DisplayWindow

/// The register's display window: every transaction, or one calendar period.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplayWindow {
    /// No date bound; the whole ledger.
    AllTime,
    /// The period of `period` granularity that begins at `start`.
    Period {
        /// Granularity.
        period: Period,
        /// First day of the window.
        start: Date,
    },
}

impl DisplayWindow {
    /// Half-open `[from, until)` date bounds; both `None` for all time.
    #[must_use = "returns the window's half-open date bounds"]
    pub fn bounds(&self) -> (Option<Date>, Option<Date>) {
        match self {
            Self::AllTime => (None, None),
            Self::Period { period, start } => (Some(*start), Some(period.advance(*start))),
        }
    }

    /// `true` when `date` falls inside the window (always, for all time).
    #[must_use = "returns whether `date` falls inside the window"]
    pub fn contains(&self, date: Date) -> bool {
        match self {
            Self::AllTime => true,
            Self::Period { period, start } => !is_outside_window(period, *start, date),
        }
    }

    /// The calendar year the window lies in, or `None` when it spans two years
    /// or is all time. A date inside that year can omit its year.
    #[must_use = "returns the single calendar year of the window, if any"]
    pub fn year(&self) -> Option<i16> {
        match self {
            Self::AllTime => None,
            Self::Period { period, start } => {
                let last = period
                    .advance(*start)
                    .saturating_sub(Span::new().days(1_i64));
                (start.year() == last.year()).then_some(start.year())
            }
        }
    }

    /// Human-readable label: `"all time"` or the period's [`window_label`].
    #[must_use = "returns the window's label without displaying it"]
    pub fn label(&self) -> String {
        match self {
            Self::AllTime => "all time".to_owned(),
            Self::Period { period, start } => window_label(period, *start),
        }
    }

    /// The granularity, or `None` for all time.
    #[must_use = "returns the window's granularity, unless it is all time"]
    pub fn period(&self) -> Option<&Period> {
        match self {
            Self::AllTime => None,
            Self::Period { period, .. } => Some(period),
        }
    }

    /// The granularity to re-anchor on when `date` is not on screen: `None`
    /// for all time (everything is on screen) or when the period window
    /// already contains `date`.
    #[must_use = "returns the granularity to re-anchor on, without moving"]
    pub fn period_excluding(&self, date: Date) -> Option<&Period> {
        if self.contains(date) {
            return None;
        }
        self.period()
    }
}

// MARK: Component

/// Parses a granularity from its `<select>` and URL value; `None` when unknown.
///
/// # Arguments
///
/// * `val` - The value string.
/// * `defaults` - Configured financial-year start and fortnightly anchor.
#[must_use = "returns the parsed `Period`, or `None` for an unknown value"]
pub fn period_from_str(val: &str, defaults: PeriodDefaults) -> Option<Period> {
    match val {
        "weekly" => Some(Period::Weekly),
        "fortnightly" => defaults
            .fortnightly_anchor
            .map(|anchor| Period::Fortnightly { anchor }),
        "monthly" => Some(Period::Monthly),
        "quarterly" => Some(Period::Quarterly),
        "financial_quarter" => Some(Period::FinancialQuarter {
            start_month: defaults.fy_start_month,
            start_day: defaults.fy_start_day,
        }),
        "financial_year" => Some(Period::FinancialYear {
            start_month: defaults.fy_start_month,
            start_day: defaults.fy_start_day,
        }),
        "calendar_year" => Some(Period::CalendarYear),
        _ => None,
    }
}

/// Parses a period granularity from a `<select>` value attribute.
#[cfg(target_arch = "wasm32")]
fn parse_period(val: &str, defaults: PeriodDefaults) -> Period {
    period_from_str(val, defaults).unwrap_or(Period::Monthly)
}

/// Converts a [`Period`] to its `<select>` and URL value string.
///
/// # Arguments
///
/// * `p` - The granularity.
#[must_use = "returns the `<select>` and URL value for `p`"]
pub fn period_to_str(p: &Period) -> &'static str {
    match p {
        Period::Weekly => "weekly",
        Period::Fortnightly { .. } => "fortnightly",
        Period::Quarterly => "quarterly",
        Period::FinancialQuarter { .. } => "financial_quarter",
        Period::FinancialYear { .. } => "financial_year",
        Period::CalendarYear => "calendar_year",
        Period::Monthly | Period::Daily | _ => "monthly",
    }
}

/// `(value, text)` pairs of every granularity, in display order.
const PERIOD_OPTIONS: [(&str, &str); 7] = [
    ("weekly", "Weekly"),
    ("fortnightly", "Fortnightly"),
    ("monthly", "Monthly"),
    ("quarterly", "Quarterly"),
    ("financial_quarter", "Financial Quarter"),
    ("financial_year", "Financial Year"),
    ("calendar_year", "Calendar Year"),
];

/// `<select>` value of the all-time entry offered by [`WindowNav`].
#[cfg(target_arch = "wasm32")]
const ALL_TIME_VALUE: &str = "all_time";

/// `(value, text)` pairs of the granularity `<select>`, in display order.
///
/// Fortnightly is offered only when an anchor is configured, since
/// [`period_from_str`] cannot build it otherwise.
///
/// # Arguments
///
/// * `defaults` - Configured financial-year start and fortnightly anchor.
///
/// # Returns
///
/// The rows the `<select>` renders.
#[must_use = "returns the rows for the granularity `<select>` to render"]
pub fn period_options(defaults: PeriodDefaults) -> Vec<(&'static str, &'static str)> {
    PERIOD_OPTIONS
        .into_iter()
        .filter(|(value, _)| *value != "fortnightly" || defaults.fortnightly_anchor.is_some())
        .collect()
}

/// Stateless `◀ label ▶` plus a granularity `<select>`. Owns no signals; the
/// wrapper decides what each control does.
///
/// # Arguments
///
/// * `label` - Window label text.
/// * `show_steps` - Render the `◀`/`▶` buttons.
/// * `selected` - Value of the active `<option>`.
/// * `options` - `(value, text)` pairs for the `<select>`.
/// * `on_prev` / `on_next` - Step callbacks.
/// * `on_latest` - Jumps to the latest period; `None` renders no button.
/// * `latest_disabled` - Disables the jump button alone.
/// * `on_select` - Receives the chosen `<option>` value.
/// * `compact` - Trims chrome for tight contexts.
/// * `disabled` - Dims the control and blocks interaction.
#[cfg(target_arch = "wasm32")]
#[component]
fn NavChrome(
    /// Window label text.
    label: Signal<String>,
    /// Render the `◀`/`▶` buttons.
    show_steps: Signal<bool>,
    /// Value of the active `<option>`.
    selected: Signal<&'static str>,
    /// `(value, text)` pairs for the `<select>`.
    options: Vec<(&'static str, &'static str)>,
    /// Called when the `◀` button is clicked.
    on_prev: Callback<()>,
    /// Called when the `▶` button is clicked.
    on_next: Callback<()>,
    /// Jumps to the latest period; `None` renders no button.
    #[prop(optional_no_strip)]
    on_latest: Option<Callback<()>>,
    /// Disables the jump button alone.
    #[prop(optional, into)]
    latest_disabled: Signal<bool>,
    /// Receives the chosen `<option>` value.
    on_select: Callback<String>,
    /// Trims chrome for tight contexts.
    compact: bool,
    /// Dims the control and blocks interaction.
    disabled: Signal<bool>,
) -> impl IntoView {
    let base_row_class = if compact {
        format!("{} {}", style::nav_row, style::compact)
    } else {
        style::nav_row.to_owned()
    };
    let row_class = move || {
        if disabled.get() {
            format!("{base_row_class} {}", style::disabled)
        } else {
            base_row_class.clone()
        }
    };
    // Without steps the window is all time, which the select already names.
    let window_label = move || {
        show_steps
            .get()
            .then(|| view! { <span class=style::nav_label>{label.get()}</span> })
    };
    view! {
        <div class=row_class>
            {move || {
                show_steps
                    .get()
                    .then(|| {
                        view! {
                            <button
                                class=style::nav_btn
                                aria-label="previous period"
                                disabled=move || disabled.get()
                                on:click=move |_| on_prev.run(())
                            >
                                "\u{25C0}"
                            </button>
                        }
                    })
            }} {window_label}
            {move || {
                show_steps
                    .get()
                    .then(|| {
                        view! {
                            <button
                                class=style::nav_btn
                                aria-label="next period"
                                disabled=move || disabled.get()
                                on:click=move |_| on_next.run(())
                            >
                                "\u{25B6}"
                            </button>
                        }
                    })
            }}
            {move || {
                (show_steps.get() && on_latest.is_some())
                    .then(|| {
                        view! {
                            <button
                                class=style::nav_btn
                                aria-label="latest period"
                                title="jump to the latest matching transaction"
                                disabled=move || disabled.get() || latest_disabled.get()
                                on:click=move |_| {
                                    if let Some(jump) = on_latest {
                                        jump.run(());
                                    }
                                }
                            >
                                "\u{21E5}"
                            </button>
                        }
                    })
            }}
            <select
                class=style::period_select
                aria-label="period"
                prop:value=move || selected.get()
                disabled=move || disabled.get()
                on:change=move |ev| on_select.run(event_target_value(&ev))
            >
                {options
                    .into_iter()
                    .map(|(value, text)| view! { <option value=value>{text}</option> })
                    .collect::<Vec<_>>()}
            </select>
        </div>
    }
}

/// Shared period stepper: `◀ label ▶` plus a granularity `<select>`.
///
/// The control writes both signals: `◀`/`▶` step `window_start`, and changing
/// the granularity re-snaps `window_start` to the window containing the current
/// start. It renders no page-specific chrome.
///
/// # Arguments
///
/// * `period` - Selected granularity. Owned by the page; this control writes it.
/// * `window_start` - Start of the display window. Owned by the page; written here.
/// * `compact` - When `true`, trims the label width for tight contexts.
/// * `disabled` - When `true`, dims the control and blocks interaction.
#[cfg(target_arch = "wasm32")]
#[component]
pub fn PeriodNav(
    /// Selected granularity (page-owned; written by this control).
    period: RwSignal<Period>,
    /// Display-window start (page-owned; written by this control).
    window_start: RwSignal<Date>,
    /// Trims chrome for tight contexts (e.g. a compact sticky bar).
    #[prop(optional)]
    compact: bool,
    /// When `true`, dims the control and blocks interaction (e.g. the global
    /// filter's date bounds have taken over the range).
    #[prop(optional, into)]
    disabled: Signal<bool>,
) -> impl IntoView {
    let defaults = use_period_defaults();
    view! {
        <NavChrome
            label=Signal::derive(move || window_label(&period.get(), window_start.get()))
            show_steps=Signal::derive(|| true)
            selected=Signal::derive(move || period_to_str(&period.get()))
            options=period_options(defaults)
            on_prev=Callback::new(move |()| {
                window_start.update(|ws| *ws = step_window(&period.get(), *ws, false));
            })
            on_next=Callback::new(move |()| {
                window_start.update(|ws| *ws = step_window(&period.get(), *ws, true));
            })
            on_select=Callback::new(move |value: String| {
                let new_period = parse_period(&value, defaults);
                window_start.update(|ws| *ws = window_containing(&new_period, *ws));
                period.set(new_period);
            })
            compact=compact
            disabled=disabled
        />
    }
}

/// Window stepper for the accounts page: [`NavChrome`] plus an `All time`
/// entry and an optional jump to the latest period. In all time the step and
/// jump buttons are not rendered; choosing a granularity lands on the period
/// containing today. Steps report [`History::Replace`]; a granularity choice
/// reports [`History::Push`].
///
/// # Arguments
///
/// * `window` - The display window shown.
/// * `on_change` - Receives the next window and how it enters history.
/// * `on_latest` - Jumps to the latest period; `None` hides the button.
/// * `latest_busy` - Disables the jump while it is fetching.
/// * `compact` - Trims chrome for tight contexts.
/// * `disabled` - Dims the control and blocks interaction.
#[cfg(target_arch = "wasm32")]
#[component]
pub fn WindowNav(
    /// The display window shown.
    #[prop(into)]
    window: Signal<DisplayWindow>,
    /// Receives the next window and how it enters history.
    on_change: Callback<(DisplayWindow, History)>,
    /// Jumps to the latest period; `None` hides the button.
    #[prop(optional_no_strip)]
    on_latest: Option<Callback<()>>,
    /// Disables the jump while it is fetching.
    #[prop(optional, into)]
    latest_busy: Signal<bool>,
    /// Trims chrome for tight contexts.
    #[prop(optional)]
    compact: bool,
    /// Dims the control and blocks interaction.
    #[prop(optional, into)]
    disabled: Signal<bool>,
) -> impl IntoView {
    let defaults = use_period_defaults();
    let mut options = vec![(ALL_TIME_VALUE, "All time")];
    options.extend(period_options(defaults));
    let step = move |forward: bool| {
        if let DisplayWindow::Period { period, start } = window.get_untracked() {
            let start = step_window(&period, start, forward);
            on_change.run((DisplayWindow::Period { period, start }, History::Replace));
        }
    };
    view! {
        <NavChrome
            label=Signal::derive(move || window.with(DisplayWindow::label))
            show_steps=Signal::derive(move || window.with(|w| w.period().is_some()))
            selected=Signal::derive(move || {
                window.with(|w| w.period().map_or(ALL_TIME_VALUE, period_to_str))
            })
            options=options
            on_prev=Callback::new(move |()| step(false))
            on_next=Callback::new(move |()| step(true))
            on_select=Callback::new(move |value: String| {
                if value == ALL_TIME_VALUE {
                    on_change.run((DisplayWindow::AllTime, History::Push));
                    return;
                }
                let period = parse_period(&value, defaults);
                let anchor = window
                    .with_untracked(|w| match w {
                        DisplayWindow::Period { start, .. } => *start,
                        DisplayWindow::AllTime => jiff::ZonedDateTime::now().date(),
                    });
                on_change
                    .run((
                        DisplayWindow::Period {
                            start: window_containing(&period, anchor),
                            period,
                        },
                        History::Push,
                    ));
            })
            on_latest=on_latest
            latest_disabled=latest_busy
            compact=compact
            disabled=disabled
        />
    }
}

#[cfg(all(debug_assertions, target_arch = "wasm32"))]
pub mod qa;

// MARK: Tests

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    // MARK: period_options

    #[test]
    fn period_options_omit_fortnightly_without_an_anchor() {
        let options = period_options(PeriodDefaults::FALLBACK);
        assert_eq!(options.len(), 6);
        assert!(options.iter().all(|(value, _)| *value != "fortnightly"));
    }

    #[test]
    fn period_options_offer_fortnightly_with_an_anchor() {
        let defaults = PeriodDefaults {
            fortnightly_anchor: Some(Date::constant(2026, 3, 2)),
            ..PeriodDefaults::FALLBACK
        };
        let options = period_options(defaults);
        assert_eq!(options.len(), 7);
        assert_eq!(options.get(1), Some(&("fortnightly", "Fortnightly")));
    }

    // MARK: period_from_str

    #[test]
    fn fortnightly_uses_the_configured_anchor() {
        let anchor = Date::constant(2026, 3, 2);
        let defaults = PeriodDefaults {
            fortnightly_anchor: Some(anchor),
            ..PeriodDefaults::FALLBACK
        };
        assert_eq!(
            period_from_str("fortnightly", defaults),
            Some(Period::Fortnightly { anchor })
        );
    }

    #[test]
    fn fortnightly_without_an_anchor_is_unknown() {
        assert_eq!(
            period_from_str("fortnightly", PeriodDefaults::FALLBACK),
            None
        );
    }

    // MARK: DisplayWindow::year

    #[rstest]
    #[case::all_time(DisplayWindow::AllTime, None)]
    #[case::month(
        DisplayWindow::Period { period: Period::Monthly, start: Date::constant(2025, 12, 1) },
        Some(2025)
    )]
    #[case::calendar_year(
        DisplayWindow::Period { period: Period::CalendarYear, start: Date::constant(2025, 1, 1) },
        Some(2025)
    )]
    #[case::week_across_new_year(
        DisplayWindow::Period { period: Period::Weekly, start: Date::constant(2025, 12, 29) },
        None
    )]
    #[case::financial_year(
        DisplayWindow::Period {
            period: Period::FinancialYear { start_month: 7, start_day: 1 },
            start: Date::constant(2025, 7, 1),
        },
        None
    )]
    fn display_window_year_is_set_only_within_one_calendar_year(
        #[case] window: DisplayWindow,
        #[case] expected: Option<i16>,
    ) {
        assert_eq!(window.year(), expected);
    }

    // MARK: is_outside_window

    #[rstest]
    // Monthly window starting 2026-06-01.
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 6, 15), false)] /* inside */
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 6, 1), false)] /* first day inside */
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 6, 30), false)] /* last day inside */
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 5, 31), true)] /* day before */
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 7, 1), true)] /* day after (exclusive end) */
    fn is_outside_window_monthly(
        #[case] window_start: Date,
        #[case] date: Date,
        #[case] expected: bool,
    ) {
        assert_eq!(
            is_outside_window(&Period::Monthly, window_start, date),
            expected
        );
    }

    #[rstest]
    // Calendar-year window starting 2025-01-01.
    #[case(Date::constant(2025, 1, 1), Date::constant(2025, 12, 31), false)] /* inside */
    #[case(Date::constant(2025, 1, 1), Date::constant(2026, 1, 1), true)] /* next year */
    #[case(Date::constant(2025, 1, 1), Date::constant(2024, 12, 31), true)] /* prev year */
    fn is_outside_window_calendar_year(
        #[case] window_start: Date,
        #[case] date: Date,
        #[case] expected: bool,
    ) {
        assert_eq!(
            is_outside_window(&Period::CalendarYear, window_start, date),
            expected
        );
    }

    // MARK: DisplayWindow

    #[test]
    fn all_time_has_no_bounds_and_contains_everything() {
        let w = DisplayWindow::AllTime;
        assert_eq!(w.bounds(), (None, None));
        assert!(w.contains(Date::constant(1990, 1, 1)));
        assert_eq!(w.label(), "all time");
        assert_eq!(w.period(), None);
    }

    #[test]
    fn period_window_bounds_are_half_open() {
        let w = DisplayWindow::Period {
            period: Period::Monthly,
            start: Date::constant(2026, 6, 1),
        };
        assert_eq!(
            w.bounds(),
            (
                Some(Date::constant(2026, 6, 1)),
                Some(Date::constant(2026, 7, 1))
            )
        );
        assert!(w.contains(Date::constant(2026, 6, 30)));
        assert!(!w.contains(Date::constant(2026, 7, 1)));
        assert_eq!(w.label(), "June 2026");
        assert_eq!(w.period(), Some(&Period::Monthly));
    }

    #[test]
    fn all_time_never_excludes_a_date() {
        let w = DisplayWindow::AllTime;
        assert_eq!(w.period_excluding(Date::constant(1990, 1, 1)), None);
        assert_eq!(w.period_excluding(Date::constant(2099, 12, 31)), None);
    }

    #[test]
    fn period_window_excludes_dates_outside_its_half_open_range() {
        let w = DisplayWindow::Period {
            period: Period::Monthly,
            start: Date::constant(2026, 6, 1),
        };
        assert_eq!(w.period_excluding(Date::constant(2026, 6, 1)), None);
        assert_eq!(w.period_excluding(Date::constant(2026, 6, 30)), None);
        assert_eq!(
            w.period_excluding(Date::constant(2026, 5, 31)),
            Some(&Period::Monthly)
        );
        assert_eq!(
            w.period_excluding(Date::constant(2026, 7, 1)),
            Some(&Period::Monthly)
        );
    }
}
