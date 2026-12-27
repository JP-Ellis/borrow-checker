//! Dropdown keys shared by the budget forms.

use bc_api::BudgetIntent;
use bc_api::RolloverPolicy;

/// Maps a rollover dropdown key to its [`RolloverPolicy`].
#[must_use = "returns the policy for `key`, resetting to zero when unknown"]
pub(crate) fn rollover_from_key(key: &str) -> RolloverPolicy {
    match key {
        "carry_forward" => RolloverPolicy::CarryForward,
        "cap_at_target" => RolloverPolicy::CapAtTarget,
        _ => RolloverPolicy::ResetToZero,
    }
}

/// Maps a [`RolloverPolicy`] to its dropdown key.
#[must_use = "returns the dropdown key for the rollover policy"]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "RolloverPolicy is #[non_exhaustive]; the wildcard catches any future variants as reset_to_zero"
)]
pub(crate) fn rollover_key(policy: RolloverPolicy) -> &'static str {
    match policy {
        RolloverPolicy::CarryForward => "carry_forward",
        RolloverPolicy::CapAtTarget => "cap_at_target",
        _ => "reset_to_zero",
    }
}

/// Maps an intent dropdown key to its [`BudgetIntent`].
#[must_use = "returns the intent for `key`, `Limit` when unknown"]
pub(crate) fn intent_from_key(key: &str) -> BudgetIntent {
    match key {
        "estimate" => BudgetIntent::Estimate,
        "goal" => BudgetIntent::Goal,
        _ => BudgetIntent::Limit,
    }
}

/// Maps a [`BudgetIntent`] to its dropdown key.
#[must_use = "returns the dropdown key for the intent"]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "BudgetIntent is #[non_exhaustive]; the wildcard catches any future variants as limit"
)]
pub(crate) fn intent_key(intent: BudgetIntent) -> &'static str {
    match intent {
        BudgetIntent::Goal => "goal",
        BudgetIntent::Estimate => "estimate",
        _ => "limit",
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::BudgetIntent;
    use bc_api::RolloverPolicy;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::intent_from_key;
    use super::intent_key;
    use super::rollover_from_key;
    use super::rollover_key;

    #[rstest]
    #[case(RolloverPolicy::CarryForward)]
    #[case(RolloverPolicy::ResetToZero)]
    #[case(RolloverPolicy::CapAtTarget)]
    fn rollover_keys_round_trip(#[case] policy: RolloverPolicy) {
        assert_eq!(rollover_from_key(rollover_key(policy)), policy);
    }

    #[rstest]
    #[case(BudgetIntent::Limit)]
    #[case(BudgetIntent::Goal)]
    #[case(BudgetIntent::Estimate)]
    fn intent_keys_round_trip(#[case] intent: BudgetIntent) {
        assert_eq!(intent_from_key(intent_key(intent)), intent);
    }
}
