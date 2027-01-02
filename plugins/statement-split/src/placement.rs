//! Which statement a transaction is on.

use bc_sdk::Date;
use bc_sdk::MetaEntry;
use bc_sdk::MetaValue;

use crate::calendar::Statement;
use crate::classify::Classified;
use crate::config::Config;

/// What placed a transaction on its statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacedBy {
    /// The statement named in the transaction's metadata.
    Override,
    /// The date the bank processed the row.
    Processed,
    /// The transaction's own date, for want of a usable processed date.
    TransactionDate,
}

/// Metadata that should have placed a transaction and could not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacementFault {
    /// The statement metadata, quoted here, does not name one month.
    OverrideNotAMonth(String),
    /// A processed value is not a date.
    ProcessedNotADate,
    /// The processed dates differ.
    ProcessedDisagrees,
}

/// Where a transaction was placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// The statement whose range the transaction falls in.
    pub statement: Statement,
    /// What placed it there.
    pub by: PlacedBy,
    /// The metadata passed over on the way.
    pub faults: Vec<PlacementFault>,
}

/// Places a transaction by its statement metadata, else its processed date,
/// else its own date.
pub fn place(classified: &Classified<'_>, config: &Config) -> Placement {
    let mut faults = Vec::new();
    let transaction = classified.transaction;

    if let Some(named) = statement_named(classified, &config.statement_key) {
        if let Some(statement) = Statement::from_label(&named, config.close_day) {
            return Placement {
                statement,
                by: PlacedBy::Override,
                faults,
            };
        }
        faults.push(PlacementFault::OverrideNotAMonth(named));
    }

    let (date, by) = match processed_on(classified, &config.processed_key) {
        Ok(Some(date)) => (date, PlacedBy::Processed),
        Ok(None) => (transaction.date, PlacedBy::TransactionDate),
        Err(fault) => {
            faults.push(fault);
            (transaction.date, PlacedBy::TransactionDate)
        }
    };
    Placement {
        statement: Statement::containing(date, config.close_day),
        by,
        faults,
    }
}

/// The values filed under `key`, which the ledger holds in lower case.
fn values<'a>(metadata: &'a [MetaEntry], key: &str) -> impl Iterator<Item = &'a MetaValue> {
    metadata
        .iter()
        .filter(move |entry| entry.key.eq_ignore_ascii_case(key))
        .map(|entry| &entry.value)
}

/// The values filed under `key` on the card legs or, when none of them has one,
/// on the transaction.
fn filed<'a>(classified: &Classified<'a>, key: &str) -> Vec<&'a MetaValue> {
    let on_legs: Vec<&MetaValue> = classified
        .card_legs
        .iter()
        .flat_map(|leg| values(&leg.metadata, key))
        .collect();
    if on_legs.is_empty() {
        values(&classified.transaction.metadata, key).collect()
    } else {
        on_legs
    }
}

/// The text of the distinct values filed under `key`, or `None` when there are
/// none. Several values joined never read as a month, so none of them wins.
fn statement_named(classified: &Classified<'_>, key: &str) -> Option<String> {
    let mut named: Vec<String> = Vec::new();
    for value in filed(classified, key) {
        let text = plain(value);
        if !named.contains(&text) {
            named.push(text);
        }
    }
    (!named.is_empty()).then(|| named.join(", "))
}

/// `value` as a person would write it.
fn plain(value: &MetaValue) -> String {
    match value {
        MetaValue::Text(text) | MetaValue::Timestamp(text) | MetaValue::Account(text) => {
            text.clone()
        }
        MetaValue::Number(number) => number.to_string(),
        MetaValue::Boolean(flag) => flag.to_string(),
        MetaValue::Date(Date {
            year, month, day, ..
        }) => format!("{year:04}-{month:02}-{day:02}"),
        MetaValue::Amount(amount) => format!("{} {}", amount.value, amount.commodity),
        _ => "a value of an unknown kind".to_owned(),
    }
}

/// The date the bank processed the row.
fn processed_on(classified: &Classified<'_>, key: &str) -> Result<Option<Date>, PlacementFault> {
    let mut processed = None;
    let mut disagrees = false;
    for value in filed(classified, key) {
        let MetaValue::Date(date) = value else {
            return Err(PlacementFault::ProcessedNotADate);
        };
        disagrees |= processed.is_some_and(|earlier| earlier != *date);
        processed = Some(*date);
    }
    if disagrees {
        return Err(PlacementFault::ProcessedDisagrees);
    }
    Ok(processed)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_sdk::Amount;
    use bc_sdk::Decimal;
    use bc_sdk::report::Transaction;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;
    use crate::classify::classify;
    use crate::testing::Tx;
    use crate::testing::account_types;
    use crate::testing::config;
    use crate::testing::tx;

    /// A purchase the transaction date puts on the December statement.
    fn bought() -> Tx {
        tx((2026, 12, 14), "bakery").leg("Liabilities:Card", "-8.00")
    }

    fn text(value: &str) -> MetaValue {
        MetaValue::Text(value.to_owned())
    }

    fn date((year, month, day): (i32, u8, u8)) -> MetaValue {
        MetaValue::Date(Date::new(year, month, day))
    }

    fn placed(transaction: &Transaction) -> (String, PlacedBy, Vec<PlacementFault>) {
        let config = config();
        let classified = classify(transaction, &config, "AUD", &account_types(transaction))
            .expect("the transaction has a card leg");
        let placement = place(&classified, &config);
        (placement.statement.label(), placement.by, placement.faults)
    }

    #[rstest]
    #[case::override_wins(Some("2026-11"), Some((2026, 12, 3)), (2026, 12, 3), "2026-11", PlacedBy::Override, 0)]
    #[case::processed_straddles_the_close(None, Some((2026, 12, 16)), (2026, 12, 14), "2027-01", PlacedBy::Processed, 0)]
    #[case::no_processed_falls_back(None, None, (2026, 12, 14), "2026-12", PlacedBy::TransactionDate, 0)]
    #[case::bad_override_falls_through(Some("december"), Some((2026, 12, 3)), (2026, 12, 3), "2026-12", PlacedBy::Processed, 1)]
    fn place_in_order(
        #[case] statement_meta: Option<&str>,
        #[case] processed: Option<(i32, u8, u8)>,
        #[case] on: (i32, u8, u8),
        #[case] label: &str,
        #[case] by: PlacedBy,
        #[case] faults: usize,
    ) {
        let mut transaction = tx(on, "bakery").leg("Liabilities:Card", "-8.00");
        if let Some(value) = statement_meta {
            transaction = transaction.meta("statement", text(value));
        }
        if let Some(value) = processed {
            transaction = transaction.meta("processed", date(value));
        }

        let (found_label, found_by, found_faults) = placed(&transaction.build());

        assert_eq!(
            (found_label.as_str(), found_by, found_faults.len()),
            (label, by, faults)
        );
    }

    #[rstest]
    #[case::words(&[text("december")], "december")]
    #[case::a_date(&[date((2026, 11, 3))], "2026-11-03")]
    #[case::a_number(&[MetaValue::Number(Decimal::new(20_265, 1))], "2026.5")]
    #[case::a_flag(&[MetaValue::Boolean(true)], "true")]
    #[case::a_timestamp(&[MetaValue::Timestamp("2026-11-03T09:00:00Z".to_owned())], "2026-11-03T09:00:00Z")]
    #[case::an_amount(&[MetaValue::Amount(Amount::new(Decimal::new(800, 2), "AUD"))], "8.00 AUD")]
    #[case::an_account(&[MetaValue::Account("Assets:Cash".to_owned())], "Assets:Cash")]
    #[case::two_months(&[text("2026-10"), text("2026-11")], "2026-10, 2026-11")]
    fn an_override_that_names_no_one_month_is_quoted(
        #[case] values: &[MetaValue],
        #[case] quoted: &str,
    ) {
        let transaction = values.iter().fold(bought(), |built, value| {
            built.meta("statement", value.clone())
        });

        assert_eq!(
            placed(&transaction.build()),
            (
                "2026-12".to_owned(),
                PlacedBy::TransactionDate,
                vec![PlacementFault::OverrideNotAMonth(quoted.to_owned())]
            )
        );
    }

    #[test]
    fn a_processed_value_that_is_text_is_a_fault_and_falls_back() {
        let transaction = bought().meta("processed", text("2026-12-16")).build();

        assert_eq!(
            placed(&transaction),
            (
                "2026-12".to_owned(),
                PlacedBy::TransactionDate,
                vec![PlacementFault::ProcessedNotADate]
            )
        );
    }

    #[rstest]
    #[case::wins_over_the_transaction_s(
        bought().leg_meta("statement", text("2026-11")).meta("statement", text("2026-10")),
        ("2026-11", PlacedBy::Override, None)
    )]
    #[case::differs_between_legs(
        bought()
            .leg_meta("statement", text("2026-11"))
            .leg("Liabilities:Card", "-0.90")
            .leg_meta("statement", text("2026-10")),
        ("2026-12", PlacedBy::TransactionDate, Some("2026-11, 2026-10"))
    )]
    fn an_override_on_the_card_leg(
        #[case] transaction: Tx,
        #[case] (label, by, quoted): (&str, PlacedBy, Option<&str>),
    ) {
        let faults = quoted
            .map(|text| PlacementFault::OverrideNotAMonth(text.to_owned()))
            .into_iter()
            .collect();

        assert_eq!(placed(&transaction.build()), (label.to_owned(), by, faults));
    }

    #[test]
    fn the_card_leg_s_processed_date_wins_over_the_transaction_s() {
        let transaction = bought()
            .leg_meta("processed", date((2026, 12, 16)))
            .meta("processed", date((2026, 11, 3)))
            .build();

        assert_eq!(
            placed(&transaction),
            ("2027-01".to_owned(), PlacedBy::Processed, vec![])
        );
    }

    #[test]
    fn two_card_legs_with_different_processed_dates_disagree() {
        let transaction = bought()
            .leg_meta("processed", date((2026, 12, 16)))
            .leg("Liabilities:Card", "-0.90")
            .leg_meta("processed", date((2026, 12, 17)))
            .build();

        assert_eq!(
            placed(&transaction),
            (
                "2026-12".to_owned(),
                PlacedBy::TransactionDate,
                vec![PlacementFault::ProcessedDisagrees]
            )
        );
    }

    #[rstest]
    #[case::processed("processed", date((2026, 12, 16)), PlacedBy::Processed)]
    #[case::statement("statement", text("2026-11"), PlacedBy::Override)]
    fn a_configured_key_matches_in_any_case(
        #[case] key: &str,
        #[case] value: MetaValue,
        #[case] by: PlacedBy,
    ) {
        let mut config = config();
        config.processed_key = "Processed".to_owned();
        config.statement_key = "Statement".to_owned();
        let transaction = bought().meta(key, value).build();
        let classified = classify(&transaction, &config, "AUD", &account_types(&transaction))
            .expect("the transaction has a card leg");

        assert_eq!(place(&classified, &config).by, by);
    }
}
