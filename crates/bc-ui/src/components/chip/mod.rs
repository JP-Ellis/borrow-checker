//! Removable chip atom: a labelled pill plus an optional `×` remove button.

#![cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::mod_module_files,
        reason = "mod.rs collocates the component source with its SCSS module file"
    )
)]
#[cfg(target_arch = "wasm32")]
use leptos::prelude::*;
use stylance::import_style;

import_style!(
    #[cfg_attr(
        not(target_arch = "wasm32"),
        expect(
            dead_code,
            reason = "chip/remove/row classes are only used in the wasm32-gated components"
        )
    )]
    style,
    "chip.module.scss"
);

/// Visual skin for a [`Chip`].
///
/// All skinned variants share one silhouette — a 6px-radius, sans-serif token
/// with uniform padding — and differ only in fill and colour, so the chip
/// family stays visually distinct from the fully-round status pill and the
/// near-square tag token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Variant {
    /// Surface-alt fill with a border. The default standalone chip
    /// (active-filter chips).
    #[default]
    Outlined,
    /// Elevated surface-accent fill, no border. Dense inline chips such as
    /// currency aliases.
    Filled,
    /// No fill, border, or padding — structure only, for chips nested inside a
    /// container that already carries the skin (the tag picker input).
    Bare,
    /// Accent-tinted fill and border for interactive affordances such as the
    /// accrual-spread chip on a posting row.
    Accent,
}

impl Variant {
    /// Returns the CSS class for this variant's skin.
    #[must_use = "returns the skin's CSS class without applying it"]
    #[inline]
    pub fn css_class(self) -> &'static str {
        match self {
            Self::Outlined => style::outlined,
            Self::Filled => style::filled,
            Self::Bare => style::bare,
            Self::Accent => style::accent,
        }
    }
}

/// A labelled chip with an optional `×` remove button.
///
/// The label is provided via `children`, so it may be plain text or a nested
/// component such as [`TagToken`](crate::components::tag_token::TagToken).
///
/// # Arguments
///
/// * `children` - The label content.
/// * `variant` - Visual skin. Defaults to [`Variant::Outlined`].
/// * `on_remove` - When `Some`, renders the trailing `×` remove button.
/// * `remove_label` - `aria-label` for the remove button. Required (non-empty)
///   whenever `on_remove` is set; debug-asserted.
/// * `title` - Hover text for the chip, if any.
#[cfg(target_arch = "wasm32")]
#[component]
pub fn Chip(
    /// The label content (plain text or a nested component).
    children: Children,
    /// Visual skin. Defaults to [`Variant::Outlined`].
    #[prop(optional)]
    variant: Variant,
    /// When `Some`, renders the trailing `×` remove button.
    #[prop(optional)]
    on_remove: Option<Callback<()>>,
    /// `aria-label` for the remove button.
    #[prop(optional, into)]
    remove_label: String,
    /// Hover text for the chip, if any.
    #[prop(into, default = None)]
    title: Option<String>,
) -> impl IntoView {
    debug_assert!(
        on_remove.is_none() || !remove_label.trim().is_empty(),
        "Chip: `remove_label` must be non-empty when `on_remove` is set, so the × button is not an unlabelled control"
    );
    let class = format!("{} {}", style::chip, variant.css_class());
    view! {
        <span class=class title=title>
            {children()}
            {on_remove
                .map(|cb| {
                    view! {
                        <button
                            class=style::remove
                            type="button"
                            aria-label=remove_label
                            on:click=move |_| cb.run(())
                        >
                            "×"
                        </button>
                    }
                })}
        </span>
    }
}

/// A flex-wrap row that lays out a set of [`Chip`]s (and, optionally, a trailing
/// input, as in the currency alias editor).
///
/// # Arguments
///
/// * `children` - The chips (and any siblings) to lay out.
/// * `testid` - Optional `data-testid` for the row element.
#[cfg(target_arch = "wasm32")]
#[component]
pub fn ChipRow(
    /// The chips (and any siblings) to lay out.
    children: Children,
    /// Optional `data-testid` for the row element.
    #[prop(optional)]
    testid: Option<String>,
) -> impl IntoView {
    view! {
        <div class=style::row data-testid=testid>
            {children()}
        </div>
    }
}

#[cfg(all(debug_assertions, target_arch = "wasm32"))]
pub mod qa;

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_ne;

    use super::Variant;

    #[test]
    fn variants_have_distinct_skin_classes() {
        assert_ne!(Variant::Outlined.css_class(), Variant::Filled.css_class());
        assert_ne!(Variant::Outlined.css_class(), Variant::Bare.css_class());
        assert_ne!(Variant::Outlined.css_class(), Variant::Accent.css_class());
        assert_ne!(Variant::Filled.css_class(), Variant::Bare.css_class());
        assert_ne!(Variant::Filled.css_class(), Variant::Accent.css_class());
        assert_ne!(Variant::Bare.css_class(), Variant::Accent.css_class());
    }
}
