//! Where a chart's bars, lines and slices sit, as fractions of the plot.

use rust_decimal::Decimal;
#[cfg(target_arch = "wasm32")]
use serde::Serialize;
#[cfg(target_arch = "wasm32")]
use tsify::Tsify;

use crate::money::fraction;

/// The part of the plot's height that one point covers, where 0 is the bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[cfg_attr(target_arch = "wasm32", tsify(rename = "ChartSpan"))]
pub struct Span {
    /// The end at zero, or on the series stacked beneath.
    pub from: f64,
    /// The end at the point's own value.
    pub to: f64,
}

/// A chart's series placed on an axis that always includes zero.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[cfg_attr(target_arch = "wasm32", tsify(rename = "ChartScale"))]
pub struct Scale {
    /// Where zero sits.
    pub zero: f64,
    /// The value at the bottom of the plot.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "DecimalString"))]
    pub min: Decimal,
    /// The value at the top of the plot.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "DecimalString"))]
    pub max: Decimal,
    /// One span per point of each series: `spans[series][point]`.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "ChartSpan[][]"))]
    pub spans: Vec<Vec<Span>>,
}

/// Places every point of `series` on one axis.
///
/// Stacked, the positive values at a position pile up from zero in series order,
/// and the negative ones pile down. Values that are all zero get the axis `0..1`.
///
/// # Returns
///
/// `None` when there is no series or no point, the series differ in length, or
/// the totals exceed [`Decimal`]'s range.
#[must_use = "returns the positions; the series are unchanged"]
pub fn scale(series: &[Vec<Decimal>], stacked: bool) -> Option<Scale> {
    let points = series.first()?.len();
    if series.iter().any(|values| values.len() != points) {
        return None;
    }
    // The top of each position's stack, on either side of zero.
    let mut above = vec![Decimal::ZERO; points];
    let mut below = vec![Decimal::ZERO; points];
    let ends = series
        .iter()
        .map(|values| {
            values
                .iter()
                .zip(above.iter_mut().zip(below.iter_mut()))
                .map(|(&value, (up, down))| {
                    if !stacked {
                        return Some((Decimal::ZERO, value));
                    }
                    let top = if value < Decimal::ZERO { down } else { up };
                    let from = *top;
                    *top = from.checked_add(value)?;
                    Some((from, *top))
                })
                .collect::<Option<Vec<_>>>()
        })
        .collect::<Option<Vec<_>>>()?;

    let tips = || ends.iter().flatten().map(|&(_, to)| to);
    let min = tips().min()?.min(Decimal::ZERO);
    let greatest = tips().max()?.max(Decimal::ZERO);
    let max = if min == greatest {
        Decimal::ONE
    } else {
        greatest
    };
    let range = max.checked_sub(min)?;
    let place = |value: Decimal| fraction(value.checked_sub(min)?, range);

    let spans = ends
        .iter()
        .map(|row| {
            row.iter()
                .map(|&(from, to)| {
                    Some(Span {
                        from: place(from)?,
                        to: place(to)?,
                    })
                })
                .collect::<Option<Vec<_>>>()
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Scale {
        zero: place(Decimal::ZERO)?,
        min,
        max,
        spans,
    })
}

/// Each value over the sum of all of them, for the slices of a pie.
///
/// # Returns
///
/// `None` when a value is negative, the sum is zero, or the sum exceeds
/// [`Decimal`]'s range.
#[must_use = "returns the shares; the values are unchanged"]
pub fn shares(values: &[Decimal]) -> Option<Vec<f64>> {
    let sum = values.iter().try_fold(Decimal::ZERO, |sum, &value| {
        if value < Decimal::ZERO {
            return None;
        }
        sum.checked_add(value)
    })?;
    if sum.is_zero() {
        return None;
    }
    values.iter().map(|&value| fraction(value, sum)).collect()
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
#[expect(
    clippy::default_numeric_fallback,
    clippy::float_arithmetic,
    clippy::float_cmp,
    reason = "expected fractions are float literals and quotients, compared exactly"
)]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    const MAX: &str = "79228162514264337593543950335";
    const MIN: &str = "-79228162514264337593543950335";

    fn decimals(values: &[&str]) -> Vec<Decimal> {
        values
            .iter()
            .map(|value| value.parse().expect("a decimal"))
            .collect()
    }

    fn scaled(series: &[Vec<&str>], stacked: bool) -> Option<Scale> {
        let parsed: Vec<_> = series.iter().map(|values| decimals(values)).collect();
        scale(&parsed, stacked)
    }

    fn ends(scale: &Scale) -> Vec<Vec<(f64, f64)>> {
        scale
            .spans
            .iter()
            .map(|spans| spans.iter().map(|span| (span.from, span.to)).collect())
            .collect()
    }

    #[rstest]
    #[case::positive_only(vec![vec!["10", "20"]], false, 0.0, vec![vec![(0.0, 0.5), (0.0, 1.0)]])]
    #[case::crossing_zero(vec![vec!["-10", "30"]], false, 0.25, vec![vec![(0.25, 0.0), (0.25, 1.0)]])]
    #[case::negative_only(vec![vec!["-10", "-20"]], false, 1.0, vec![vec![(1.0, 0.5), (1.0, 0.0)]])]
    #[case::one_point(vec![vec!["5"]], false, 0.0, vec![vec![(0.0, 1.0)]])]
    #[case::all_zero(vec![vec!["0", "0"]], false, 0.0, vec![vec![(0.0, 0.0), (0.0, 0.0)]])]
    #[case::stacked(
        vec![vec!["10", "20"], vec!["30", "20"]],
        true,
        0.0,
        vec![vec![(0.0, 0.25), (0.0, 0.5)], vec![(0.25, 1.0), (0.5, 1.0)]]
    )]
    #[case::stacked_mixed_signs(
        vec![vec!["10"], vec!["-10"]],
        true,
        0.5,
        vec![vec![(0.5, 1.0)], vec![(0.5, 0.0)]]
    )]
    #[case::stacked_negatives(
        vec![vec!["-10"], vec!["-30"]],
        true,
        1.0,
        vec![vec![(1.0, 0.75)], vec![(0.75, 0.0)]]
    )]
    fn scale_spans(
        #[case] series: Vec<Vec<&str>>,
        #[case] stacked: bool,
        #[case] zero: f64,
        #[case] spans: Vec<Vec<(f64, f64)>>,
    ) {
        let scale = scaled(&series, stacked).expect("a scale");
        assert_eq!(scale.zero, zero);
        assert_eq!(ends(&scale), spans);
    }

    #[rstest]
    #[case::stack_totals(vec![vec!["10"], vec!["30"], vec!["-5"]], true, "-5", "40")]
    #[case::each_value(vec![vec!["10"], vec!["30"], vec!["-5"]], false, "-5", "30")]
    #[case::all_zero(vec![vec!["0"]], false, "0", "1")]
    fn scale_domain(
        #[case] series: Vec<Vec<&str>>,
        #[case] stacked: bool,
        #[case] min: &str,
        #[case] max: &str,
    ) {
        let scale = scaled(&series, stacked).expect("a scale");
        assert_eq!(vec![scale.min, scale.max], decimals(&[min, max]));
    }

    #[test]
    fn a_mixed_sign_stack_stays_inside_the_plot() {
        let scale = scaled(
            &[
                vec!["0.1", "-7", "1000000000000000000000"],
                vec!["-0.2", "-0.0000000000000000000000000001", "3"],
                vec!["0.7", "11", "-1000000000000000000000"],
            ],
            true,
        )
        .expect("a scale");
        let fractions = ends(&scale)
            .into_iter()
            .flatten()
            .flat_map(|(from, to)| [from, to])
            .chain([scale.zero]);
        for value in fractions {
            assert!((0.0..=1.0).contains(&value), "{value} is outside the plot");
        }
    }

    #[rstest]
    #[case::none(vec![], false)]
    #[case::no_points(vec![vec![]], false)]
    #[case::ragged(vec![vec!["1", "2"], vec!["1"]], false)]
    #[case::stack_overflows(vec![vec![MAX], vec![MAX]], true)]
    #[case::domain_overflows(vec![vec![MAX, MIN]], false)]
    fn scale_refuses(#[case] series: Vec<Vec<&str>>, #[case] stacked: bool) {
        assert_eq!(scaled(&series, stacked), None);
    }

    #[rstest]
    #[case::thirds(&["55", "60", "360"], Some(vec![55.0 / 475.0, 60.0 / 475.0, 360.0 / 475.0]))]
    #[case::negative(&["10", "-1"], None)]
    #[case::zero_sum(&["0", "0"], None)]
    #[case::sum_overflows(&[MAX, MAX], None)]
    fn shares_of_the_sum(#[case] values: &[&str], #[case] expected: Option<Vec<f64>>) {
        // The last bit of a float depends on how the quotient reached it.
        let rounded = |shares: Vec<f64>| -> Vec<String> {
            shares.iter().map(|share| format!("{share:.12}")).collect()
        };
        assert_eq!(
            shares(&decimals(values)).map(rounded),
            expected.map(rounded)
        );
    }
}
