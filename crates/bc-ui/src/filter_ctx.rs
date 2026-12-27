//! Global filter store: the active filter, and what the palette opens on.

use bc_wasm::query::EditTarget;
use bc_wasm::query::failure as query_failure;

/// A failed load as one sentence: a query error names its spans; any other
/// error follows `prefix`.
///
/// # Arguments
///
/// * `prefix` - What failed, for errors other than a query's.
/// * `error` - The error.
/// * `query` - The query the load sent.
#[must_use = "formats the load error as a sentence without displaying it"]
pub fn load_error_text(prefix: &str, error: &bc_api::BcError, query: &str) -> String {
    if let bc_api::BcError::Query(problems) = error {
        query_failure(query, problems)
    } else {
        format!("{prefix}: {error}")
    }
}

/// What the palette opens on: its starting text and where a commit lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// Where a commit lands.
    pub target: EditTarget,
    /// The text the input starts with.
    pub text: String,
}

impl Edit {
    /// A blank palette whose commit joins the stored query.
    #[must_use = "constructs a blank appending edit without opening the palette"]
    pub const fn append() -> Self {
        Self {
            target: EditTarget::Append,
            text: String::new(),
        }
    }

    /// A palette editing one chip's conjunct.
    ///
    /// # Arguments
    ///
    /// * `text` - The conjunct's canonical text.
    #[must_use = "constructs a conjunct edit without opening the palette"]
    pub fn conjunct(text: &str) -> Self {
        Self {
            target: EditTarget::Conjunct(text.to_owned()),
            text: text.to_owned(),
        }
    }

    /// A palette editing the whole stored query.
    ///
    /// # Arguments
    ///
    /// * `text` - The stored query's text.
    #[must_use = "constructs a whole-query edit without opening the palette"]
    pub fn whole(text: &str) -> Self {
        Self {
            target: EditTarget::Whole,
            text: text.to_owned(),
        }
    }
}

/// Signal-backed pieces of the filter store; kept in a submodule so only its
/// `RwSignal`/`provide_context` internals are gated on `wasm32`, while the
/// text helpers above stay natively testable.
#[cfg(target_arch = "wasm32")]
#[expect(
    clippy::inline_modules,
    reason = "gating one submodule keeps the text helpers above natively testable"
)]
mod wasm {
    use bc_wasm::period::DisplayWindow;
    use bc_wasm::query::remove_conjunct;
    use leptos::prelude::*;
    use leptos_router::NavigateOptions;
    use leptos_router::hooks::use_location;
    use leptos_router::hooks::use_navigate;

    use crate::period_defaults::use_period_defaults;
    use crate::url_state::History;
    use crate::url_state::UrlState;

    /// The router's navigate function, kept on the thread that owns it.
    type Navigate = StoredValue<Box<dyn Fn(&str, NavigateOptions)>, LocalStorage>;

    /// Pushes `target` onto the browser history when the address bar does not
    /// already show it.
    fn push_if_not_shown(target: &str) {
        let Some(window) = leptos::web_sys::window() else {
            return;
        };
        let location = window.location();
        let shown = format!(
            "{}{}",
            location.pathname().unwrap_or_default(),
            location.search().unwrap_or_default()
        );
        if shown != target
            && let Ok(history) = window.history()
        {
            drop(history.push_state_with_url(
                &leptos::wasm_bindgen::JsValue::NULL,
                "",
                Some(target),
            ));
        }
    }

    /// Global filter state read from the URL query string, provided once at
    /// the shell root. Every write is a navigation, so back and forward
    /// restore earlier states.
    #[derive(Clone, Copy)]
    #[expect(
        clippy::partial_pub_fields,
        reason = "the filter and window are the read API; the rest is wiring"
    )]
    pub struct FilterStore {
        /// The active filter: the URL's query, with no date bounds.
        pub filter: Memo<bc_api::Filter>,
        /// The accounts page's display window.
        pub window: Memo<DisplayWindow>,
        /// The transaction the accounts register should open, if any.
        pub tx: Memo<Option<String>>,
        /// The full URL state the memos above are derived from.
        state: Memo<UrlState>,
        /// The current path, kept when a write changes only the query string.
        pathname: Signal<String>,
        /// Performs the navigation behind every write.
        navigate: Navigate,
    }

    impl FilterStore {
        /// Builds a store over a location's pieces and a navigate function.
        fn from_location(
            pathname: Signal<String>,
            search: Signal<String>,
            navigate: Navigate,
        ) -> Self {
            let defaults = use_period_defaults();
            let state = Memo::new(move |_| search.with(|s| UrlState::from_search(s, defaults).0));
            let filter = Memo::new(move |_| {
                state.with(|s| bc_api::Filter::new(s.query.clone(), None, None))
            });
            let window = Memo::new(move |_| state.with(|s| s.window.clone()));
            let tx = Memo::new(move |_| state.with(|s| s.tx.clone()));
            Self {
                filter,
                window,
                tx,
                state,
                pathname,
                navigate,
            }
        }

        /// Navigates to `next` on the current path.
        fn go(&self, next: &UrlState, history: History) {
            self.open(&self.pathname.get_untracked(), next, history);
        }

        /// Navigates to `next` on `path`, which may be another page.
        ///
        /// # Arguments
        ///
        /// * `path` - An in-app path with no query string.
        /// * `next` - The state to show there.
        /// * `history` - Whether the write pushes or replaces.
        pub fn open(&self, path: &str, next: &UrlState, history: History) {
            let url = format!("{path}{}", next.to_search());
            let options = NavigateOptions {
                replace: history == History::Replace,
                scroll: false,
                ..NavigateOptions::default()
            };
            self.navigate.with_value(|nav| nav(&url, options));
            // The router skips its `pushState` when the target equals the last
            // entry of its private path stack, which a back and forward leaves stale.
            if history == History::Push {
                push_if_not_shown(&url);
            }
        }

        /// Navigates to `next`; does nothing when it is already current.
        ///
        /// # Arguments
        ///
        /// * `next` - The query and window to show.
        /// * `history` - Whether the write pushes or replaces.
        #[expect(
            clippy::needless_pass_by_value,
            reason = "callers hand over a freshly built state"
        )]
        pub fn set(&self, next: UrlState, history: History) {
            if self.state.with_untracked(|s| *s != next) {
                self.go(&next, history);
            }
        }

        /// The current URL state. Untracked.
        #[must_use = "returns the current URL state without tracking it"]
        pub fn current(&self) -> UrlState {
            self.state.get_untracked()
        }

        /// Drops the transaction to open, overwriting the current history entry.
        pub fn clear_tx(&self) {
            self.set(self.state.get_untracked().without_tx(), History::Replace);
        }

        /// Replaces the query, keeping the window.
        ///
        /// # Arguments
        ///
        /// * `query` - The new query text.
        /// * `history` - Whether the write pushes or replaces.
        pub fn set_query(&self, query: String, history: History) {
            let mut next = self.state.get_untracked().without_tx();
            next.query = query;
            self.set(next, history);
        }

        /// Replaces the window, keeping the query.
        ///
        /// # Arguments
        ///
        /// * `window` - The new display window.
        /// * `history` - Whether the write pushes or replaces.
        pub fn set_window(&self, window: DisplayWindow, history: History) {
            let mut next = self.state.get_untracked().without_tx();
            next.window = window;
            self.set(next, history);
        }

        /// Removes the chip whose conjunct prints as `target`.
        ///
        /// # Arguments
        ///
        /// * `target` - The chip's `text`.
        pub fn remove_chip(&self, target: &str) {
            let next = self
                .filter
                .with_untracked(|f| remove_conjunct(&f.query, target));
            self.set_query(next, History::Push);
        }

        /// `path` with the current query string, so a link keeps the filter
        /// and window. Reactive.
        ///
        /// # Arguments
        ///
        /// * `path` - An in-app path with no query string.
        #[must_use = "returns the link with the current query string, without navigating"]
        pub fn href(&self, path: &str) -> String {
            let search = self.state.with(|s| s.clone().without_tx().to_search());
            format!("{path}{search}")
        }
    }

    /// Provides the URL-backed [`FilterStore`] into context and rewrites a
    /// non-canonical query string in place. Call once at the shell root.
    ///
    /// # Returns
    ///
    /// The provided [`FilterStore`] handle.
    #[must_use = "returns the provided `FilterStore`, which is also put into context"]
    pub fn provide_filter_store() -> FilterStore {
        let location = use_location();
        let nav = use_navigate();
        let navigate: Navigate =
            StoredValue::new_local(Box::new(move |url: &str, options| nav(url, options)));
        let store =
            FilterStore::from_location(location.pathname.into(), location.search.into(), navigate);
        let defaults = use_period_defaults();
        Effect::new(move |_| {
            let (state, canonical) = location.search.with(|s| UrlState::from_search(s, defaults));
            if !canonical {
                untrack(|| store.go(&state, History::Replace));
            }
        });
        provide_context(store);
        store
    }

    /// Reads the [`FilterStore`] from context; outside the shell, a detached
    /// empty store whose writes do nothing.
    ///
    /// # Returns
    ///
    /// The [`FilterStore`] handle from context, or a detached one.
    #[must_use = "returns the context's `FilterStore`, or a detached one"]
    pub fn use_filter_store() -> FilterStore {
        use_context::<FilterStore>().unwrap_or_else(|| {
            FilterStore::from_location(
                Signal::stored(String::new()),
                Signal::stored(String::new()),
                StoredValue::new_local(Box::new(|_: &str, _| {})),
            )
        })
    }

    /// Opens the command palette on an [`super::Edit`]; provided once at the
    /// shell root.
    #[derive(Clone, Copy)]
    pub struct PaletteOpener(Callback<super::Edit>);

    impl PaletteOpener {
        /// Opens the palette on `edit`.
        ///
        /// # Arguments
        ///
        /// * `edit` - The starting text and where a commit lands.
        pub fn open(&self, edit: super::Edit) {
            self.0.run(edit);
        }
    }

    /// Provides the palette opener into context. Call once, at the shell root.
    ///
    /// # Arguments
    ///
    /// * `open` - Opens the palette on an edit.
    pub fn provide_palette_opener(open: Callback<super::Edit>) {
        provide_context(PaletteOpener(open));
    }

    /// Reads the palette opener from context; outside the shell it does nothing.
    ///
    /// # Returns
    ///
    /// The opener from context, or one that ignores every edit.
    #[must_use = "returns the palette opener without opening the palette"]
    pub fn use_palette_opener() -> PaletteOpener {
        use_context::<PaletteOpener>().unwrap_or_else(|| PaletteOpener(Callback::new(|_| {})))
    }
}

#[cfg(target_arch = "wasm32")]
pub use wasm::FilterStore;
#[cfg(target_arch = "wasm32")]
#[expect(
    unused_imports,
    reason = "re-exported for callers naming the PaletteOpener type explicitly; \
              current call sites only use type inference via use_palette_opener()"
)]
pub use wasm::PaletteOpener;
#[cfg(target_arch = "wasm32")]
pub use wasm::provide_filter_store;
#[cfg(target_arch = "wasm32")]
pub use wasm::provide_palette_opener;
#[cfg(target_arch = "wasm32")]
pub use wasm::use_filter_store;
#[cfg(target_arch = "wasm32")]
pub use wasm::use_palette_opener;

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::BcError;
    use bc_api::QueryProblem;
    use bc_wasm::query::EditTarget;
    use pretty_assertions::assert_eq;

    use super::Edit;
    use super::load_error_text;

    #[test]
    fn a_load_error_names_query_problems_and_keeps_others() {
        let query = BcError::Query(vec![QueryProblem::new("unknown key '@pyee'", 0, 5)]);
        assert_eq!(
            load_error_text("Couldn't load transactions", &query, "@pyee:x"),
            "The filter didn\u{2019}t run: unknown key '@pyee' (at \u{201c}@pyee\u{201d})."
        );
        let other = BcError::Internal("disk full".to_owned());
        assert_eq!(
            load_error_text("Couldn't load transactions", &other, "@pyee:x"),
            format!("Couldn't load transactions: {other}")
        );
    }

    #[test]
    fn edits_open_with_their_text() {
        assert_eq!(
            Edit::append(),
            Edit {
                target: EditTarget::Append,
                text: String::new()
            }
        );
        assert_eq!(
            Edit::conjunct("tag:me"),
            Edit {
                target: EditTarget::Conjunct("tag:me".to_owned()),
                text: "tag:me".to_owned()
            }
        );
        assert_eq!(
            Edit::whole("a b"),
            Edit {
                target: EditTarget::Whole,
                text: "a b".to_owned()
            }
        );
    }
}
