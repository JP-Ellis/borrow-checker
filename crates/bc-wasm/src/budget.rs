//! What the budget forms work out before a save: the value of a typed target,
//! and the intent a new budget starts with.

use bc_api::AccountType;
use bc_api::BudgetIntent;
use rust_decimal::Decimal;

/// The value to preview beside a target box, when its text is an expression.
///
/// It reads the text as the server does when it stores a target, so text that
/// fails here cannot be saved.
///
/// # Arguments
///
/// * `text` - The target box's text.
///
/// # Returns
///
/// The expression's value, or `None` for a blank box or a plain number.
///
/// # Errors
///
/// Returns a message for the user when a comma is not digit grouping or the
/// text does not evaluate.
pub fn preview_target(text: &str) -> Result<Option<Decimal>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let (value, expr) = bc_expr::split_typed(trimmed).map_err(|e| e.message().to_owned())?;
    Ok(expr.map(|_| value))
}

/// Default intent for a newly picked account: `Limit` for `Expense`, `Goal`
/// otherwise.
///
/// Mirrors `bc_models::BudgetIntent::default_for`, which the WASM bundle
/// cannot link; a native test pins the two together.
///
/// # Arguments
///
/// * `account_type` - The picked account's type.
///
/// # Returns
///
/// The intent the server gives a budget on such an account.
#[must_use = "returns the default intent without applying it to the form"]
pub fn default_intent_for(account_type: AccountType) -> BudgetIntent {
    if account_type == AccountType::Expense {
        BudgetIntent::Limit
    } else {
        BudgetIntent::Goal
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;

    use super::*;

    #[rstest]
    #[case("", Ok(None))]
    #[case("250.00", Ok(None))]
    #[case("(30.00 / 4)", Ok(Some(dec!(7.5))))]
    #[case("1 / 0", Err("division by zero".to_owned()))]
    #[case("1,50", Err("amount needs a decimal point (e.g. 1.50)".to_owned()))]
    fn preview_cases(#[case] text: &str, #[case] expected: Result<Option<Decimal>, String>) {
        assert_eq!(preview_target(text), expected);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[rstest]
    #[case(bc_models::AccountType::Asset)]
    #[case(bc_models::AccountType::Liability)]
    #[case(bc_models::AccountType::Equity)]
    #[case(bc_models::AccountType::Income)]
    #[case(bc_models::AccountType::Expense)]
    fn default_intent_matches_the_model(#[case] account_type: bc_models::AccountType) {
        let model = BudgetIntent::from(bc_models::BudgetIntent::default_for(account_type));
        assert_eq!(default_intent_for(account_type.into()), model);
    }
}
