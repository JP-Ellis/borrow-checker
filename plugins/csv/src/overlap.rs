//! Merging files that cover overlapping periods.

use std::collections::HashMap;

use bc_sdk::Date;
use bc_sdk::RawTransaction;

/// What makes two rows the same statement row.
///
/// The host recognises an imported row by the same fields. Amounts compare as
/// text because the host's fingerprint does. Balance and metadata are left
/// out: an export may restate either.
#[derive(Debug, PartialEq, Eq, Hash)]
struct RowKey {
    /// Year, month and day.
    date: (i32, u8, u8),
    /// The description, as imported.
    description: String,
    /// The institution's reference, if the row has one.
    reference: Option<String>,
    /// Each posting's account, with its amount and commodity.
    postings: Vec<(String, Option<(String, String)>)>,
}

impl From<&RawTransaction> for RowKey {
    fn from(row: &RawTransaction) -> Self {
        let Date {
            year, month, day, ..
        } = row.date;
        Self {
            date: (year, month, day),
            description: row.description.clone(),
            reference: row.reference.clone(),
            postings: row
                .postings
                .iter()
                .map(|posting| {
                    let amount = posting
                        .amount
                        .as_ref()
                        .map(|amount| (amount.value.to_string(), amount.commodity.clone()));
                    (posting.account.clone(), amount)
                })
                .collect(),
        }
    }
}

/// Drops the rows that an earlier file already supplied.
///
/// The longest file goes first and keeps its rows whole. The balance check
/// reads the rows of one day in document order, so a day that two exports
/// share has to come from one of them unbroken.
///
/// # Arguments
///
/// * `files` - Each file's rows, in file order.
///
/// # Returns
///
/// The files, longest first, without the repeated rows. Each distinct row
/// remains as often as it occurs in the file that repeats it most.
pub(crate) fn merge(mut files: Vec<Vec<RawTransaction>>) -> Vec<Vec<RawTransaction>> {
    files.sort_by_key(|rows| core::cmp::Reverse(rows.len()));

    let mut kept: HashMap<RowKey, usize> = HashMap::new();
    for rows in &mut files {
        let mut seen: HashMap<RowKey, usize> = HashMap::new();
        rows.retain(|row| {
            let key = RowKey::from(row);
            let supplied = kept.get(&key).copied().unwrap_or_default();
            let count = seen.entry(key).or_default();
            *count = count.saturating_add(1);
            *count > supplied
        });
        for (key, count) in seen {
            let most = kept.entry(key).or_default();
            *most = count.max(*most);
        }
    }
    files
}
